//! The render-canvas attribute wave (round 2 of the margin-fix brief): the
//! graph `pad`, the `pagedir` warning, `dpi`/`resolution`, and the `-y`
//! flag — byte pins against the reference build at test time, no committed
//! goldens (the suites' live-oracle form).
//!
//! C reference behavior, traced to source and probed on
//! `cross-validate/ref-root/bin/dot` (graphviz 16.1.0):
//!
//! * *`pad`* (`init_gvc` emit.c:3244-3256 + `init_job_pad` emit.c:3290-3307):
//!   the same `sscanf("%lf,%lf")` inch parse as `margin`, ×POINTS_PER_INCH,
//!   landing in GRAPH units — `job->bb = bb ∓ pad` (init_job_viewport
//!   emit.c:3371-3372) — so it moves the `size` zoom fit, the clip (the
//!   background polygon), the translate, and the page box.  Default: the svg
//!   render features' `default pad` 4.0 (gvrender_core_svg.c:811, the
//!   GVRENDER_PLUGIN arm, gvrender.c:95).  No clamp: a negative pad SHRINKS
//!   the job box (negative page sizes reach the clip).
//! * *`pagedir`* (emit.c:1247-1262 + init_gvc :3258-3261): `pagecode` on
//!   exactly the first two spellings; any pair whose component sum fails
//!   `abs(x)==1 && abs(y)==1` resets to B/L and warns
//!   `Warning: pagedir=%s ignored` on stderr — stdout is byte-identical
//!   (svg has one page).  Valid pairs are {L,R}×{B,T} in either position
//!   (BL/LB/BR/BT? no — probed: BL/LT/TL/RB silent; LR/TB/XX/bl/single-char
//!   warn; `BLS` reads only `B`+`L` and is silent).
//! * *`dpi`/`resolution`* (input.c:704-709 + `init_job_dpi` emit.c:3334-3353):
//!   `late_double(dpi, default = late_double(resolution, 0, 0), min 0)` —
//!   a value > 0 replaces the svg device's `default_dpi {72.,72.}`; the
//!   page ROUND chains (width/height/pageBoundingBox) and the svg core's
//!   `scale(%g %g)` (`job->scale = zoom × dpi / 72`, emit.c:3672-3673) all
//!   scale, the graph-unit geometry and the translate do not.  `size`'s
//!   zoom is dpi-independent (getdoubles2ptf converts ×72, input.c:476-501).
//! * *`-y` / `Y_invert`* (input.c:415-416 sets the global; consumers
//!   output.c:31-36 `yDir`, emit.c:1570-1581, emit.c:3685): the writers
//!   flip every y through `yDir(y, GD_bb.UR.y + GD_bb.LL.y)` — `-Tplain`
//!   (node coords, splines, edge-label pos; the `graph` header line is NOT
//!   flipped) and `-Tdot` (bb, pos, xlp, splines, lps) — while `-Tsvg` is
//!   byte-invariant (Y_GOES_DOWN selects the same translate arm either way;
//!   probed md5-identical) and `-Tcanon` never sees coordinates.
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent**.  Run with the deep sweep: `cargo test -- --ignored`.

use std::io::Write;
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
        "the reference dot is required for the canvas pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}

struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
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
// `pad` — init_job_pad → the same pagination consumer chain as margin
// ---------------------------------------------------------------------------

/// The dispatch probe: `pad=0.5` expands the job box to 126×180pt (the
/// graph's 54×108 + 2×36 per axis) and moves the clip/translate with it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_half_inch_expands_the_job_box() {
    pin_svg("digraph{pad=0.5; a->b;}");
}

/// Per-axis pads land in graph units per axis.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_per_axis() {
    pin_svg("digraph{pad=\"0.5,1\"; a->b;}");
}

/// The compound: pad and margin stack (pad widens the drawing, margin
/// widens the page around it) — probed 198×252pt with viewBox LL (36,36).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_and_margin_compose() {
    pin_svg("digraph{pad=0.5; margin=0.5; a->b;}");
}

/// `pad=0` removes the default 4-point pad: the 54×108pt drawing prints
/// 54×108 and the translate collapses to (0 108).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_zero_removes_the_default() {
    pin_svg("digraph{pad=0; a->b;}");
    pin_svg("digraph{pad=\"0,0\"; a->b;}");
    pin_svg("digraph{a->b;}");
}

/// A negative pad SHRINKS the job box: pad=-1 gives sz = (−90,−36), a 0pt
/// page, a negative viewBox, and an inverted clip (probed translate(-72 36)).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_negative_shrinks_the_job_box() {
    pin_svg("digraph{pad=-1; a->b;}");
    pin_svg("digraph{pad=-1; margin=-1; a->b;}");
}

/// Parse corners: `abc`/`,-3` unset; `1x,2`/`0.5,` count-1 pads both axes;
/// `0,0` sets zero.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_parse_corners() {
    pin_svg("digraph{pad=abc; a->b;}");
    pin_svg("digraph{pad=\"1x,2\"; a->b;}");
    pin_svg("digraph{pad=\"0.5,\"; a->b;}");
    pin_svg("digraph{pad=\",-3\"; a->b;}");
}

/// The pad moves the `size` zoom fit (`Z = fmin(size/sz)` over the PADDED
/// size), and composes with margin + centering under rotation.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_moves_the_size_fit_and_composes() {
    pin_svg("digraph{pad=0.5; size=\"1,1\"; a->b;}");
    pin_svg("digraph{pad=0.5; rotate=90; a->b;}");
    pin_svg("digraph{pad=0.5; size=\"1,1\"; margin=0.5; center=true; a->b;}");
    pin_svg("digraph{pad=3; a->b;}");
}

// ---------------------------------------------------------------------------
// `pagedir` — init_job_pagination's pagecode block (the warning is the whole
// svg surface; stdout stays byte-identical)
// ---------------------------------------------------------------------------

/// The invalid spellings warn on stderr with the attr's own bytes; stdout is
/// unchanged (svg has one page).  `XX`/`bl` code (0,0); `LR`/`TB` are
/// opposite steps summing to zero.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_invalid_warns_stdout_unchanged() {
    pin_svg("digraph{pagedir=LR; a->b;}");
    pin_svg("digraph{pagedir=TB; a->b;}");
    pin_svg("digraph{pagedir=XX; a->b;}");
    pin_svg("digraph{pagedir=bl; a->b;}");
}

/// A ONE-character spelling reads `pagedir[1] == '\0'` → (0,0) → warns;
/// a THIRD character is never read — `BLS` codes B+L and is silent.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_reads_exactly_two_characters() {
    pin_svg("digraph{pagedir=B; a->b;}");
    pin_svg("digraph{pagedir=L; a->b;}");
    pin_svg("digraph{pagedir=BLS; a->b;}");
}

/// The silent valid pairs are exactly {L,R}×{B,T} in either position
/// (component sums (±1,±1)): BL/LB/BR/LT/RB/RT/TL/TR; absent and `""`
/// keep "BL" (init_gvc's `p[0]` gate).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_valid_pairs_are_silent() {
    pin_svg("digraph{pagedir=BL; a->b;}");
    pin_svg("digraph{pagedir=LT; a->b;}");
    pin_svg("digraph{pagedir=RB; a->b;}");
    pin_svg("digraph{pagedir=TL; a->b;}");
    pin_svg("digraph{pagedir=\"\"; a->b;}");
    pin_svg("digraph{a->b;}");
}

/// The warning keeps its pagination-time order against an emit-time
/// warning (gvRenderJobs:4294 precedes the emit walk): the pagedir line
/// comes FIRST on stderr.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_warning_precedes_emit_warnings() {
    pin_svg("digraph{pagedir=LR; a->b [style=\"invis\"]; b [color=\"[0.5,red]\"];}");
}

// ---------------------------------------------------------------------------
// `dpi`/`resolution` — init_job_dpi + the svg core's scale emission
// ---------------------------------------------------------------------------

/// `dpi=96` scales the page ROUND chains (62pt → 83pt = ROUND(62×96/72)),
/// the viewBox, and the `scale(%g %g)` string (zoom × 96/72 = 1.33333);
/// the graph-unit geometry and the translate do not move.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dpi_scales_page_and_scale_string() {
    pin_svg("digraph{dpi=96; a->b;}");
    pin_svg("digraph{resolution=96; a->b;}");
    pin_svg("digraph{dpi=300; a->b;}");
    pin_svg("digraph{dpi=\"96.5\"; a->b;}");
}

/// `resolution` is the fallback; a set `dpi` wins even when it names the
/// default (probed `resolution=96;dpi=72` → the plain 62pt page).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn resolution_is_the_dpi_fallback() {
    pin_svg("digraph{resolution=96;dpi=72; a->b;}");
}

/// `late_double`'s arms: an empty/invalid value or a value that clamps to
/// the 0 minimum (`dpi=bad`, `dpi=0`, `dpi=-5`, `dpi=nan`) falls back to
/// the device default; `96abc` is the strtod prefix (96).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dpi_parse_corners_fall_back_to_the_device_default() {
    pin_svg("digraph{dpi=bad; a->b;}");
    pin_svg("digraph{dpi=0; a->b;}");
    pin_svg("digraph{dpi=-5; a->b;}");
    pin_svg("digraph{dpi=nan; a->b;}");
    pin_svg("digraph{dpi=96abc; a->b;}");
    pin_svg("digraph{dpi=\" 96 \"; a->b;}");
    pin_svg("digraph{dpi=0.5; a->b;}");
}

/// The triple compound with the pagination attrs, rotation, and the size
/// fit (whose zoom is dpi-INDEPENDENT — getdoubles2ptf converts ×72 — so
/// the scale string carries the whole dpi effect: probed
/// `scale(0.827586)` = 0.62069 × 96/72); `dpi=inf` drives the ROUND chain
/// to INT_MIN.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dpi_composes_with_margin_pad_size_rotation() {
    pin_svg("digraph{dpi=96; margin=0.5; a->b;}");
    pin_svg("digraph{dpi=96; pad=0.5; margin=0.5; a->b;}");
    pin_svg("digraph{dpi=96; pad=0.5; a->b;}");
    pin_svg("digraph{dpi=96; size=\"1,1\"; a->b;}");
    pin_svg("digraph{dpi=96; rotate=90; a->b;}");
    pin_svg("digraph{dpi=inf; a->b;}");
}

// ---------------------------------------------------------------------------
// `-y` / `Y_invert` — input.c:415-416 + output.c's yDir writers
// ---------------------------------------------------------------------------

/// The pin: our bytes/rc equal the oracle's for `src` under a full argument
/// list (the flag-position pins).
fn pin_args(args: &[&str], src: &str) {
    let label = format!("{args:?} {src:?}");
    let expected = run(&oracle(), args, src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), args, src);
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

/// `-y -Tplain` flips node coordinates, spline points and the edge-label
/// pos through `yDir(y, PS2INCH(GD_bb.UR.y + GD_bb.LL.y))` (output.c:79)
/// while the `graph` header keeps the raw bb (output.c:140-144 — probed:
/// node a 1.25 → 0.25, header `1 0.75 1.5` unchanged).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_flips_plain_coordinates() {
    pin_args(&["-y", "-Tplain"], "digraph{a->b;}");
    pin_args(
        &["-y", "-Tplain"],
        "digraph{a->b [label=\"e\"]; a->c [label=\"f\"];}",
    );
}

/// `-y -Tdot` flips the attached geometry through `yDir(y, offsets.Y)` —
/// the graph/cluster `bb`, node `pos`, `xlp`, splines, `lp` (output.c:236-
/// 237/:241/:295-311) — probed `bb="0,108,54,0"` where no-flag prints
/// `bb="0,0,54,108"`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_flips_dot_geometry() {
    pin_args(
        &["-y", "-Tdot"],
        "digraph{subgraph cluster0{a->b [label=\"e\"];} c [xlabel=\"x\"];}",
    );
    pin_args(&["-y", "-Tdot"], "digraph{a->b;}");
}

/// `-Tsvg` is byte-INVARIANT under `-y` (its GVRENDER_Y_GOES_DOWN flag
/// already selects the `-clip.UR.y` translate arm, emit.c:1570-1581, and
/// its devscale is unreachable under DOES_TRANSFORM — probed md5-identical
/// on the whole document), and `-Tcanon` never sees coordinates.  `-yy`
/// repeats the letter harmlessly (one flag character per token).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_is_invariant_for_svg_and_canon() {
    pin_args(&["-y", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-y", "-Tcanon"], "digraph{a->b;}");
    pin_args(&["-yy", "-Tsvg"], "digraph{a->b;}");
}

/// C's flag loop is ONE flag character per token (`rest = &argv[i][2]`,
/// input.c:279) and the no-value flags never read `rest` — a bundled tail
/// (`-y=1`, `-x=1`) is silently dropped, rc 0, never re-parsed as flags.
/// (`-Ofoo`/`-c2`/`-P2` also drop the tail, but each flag carries its own
/// unported BEHAVIOR — see the `-O` divergence pin and the README.)
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn no_value_flags_own_the_whole_token() {
    pin_args(&["-y=1", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-x=1", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-yy", "-Tsvg"], "digraph{a->b;}");
}

/// `-O`'s auto output filename (args.c:97-99 sets `auto_outfile_names`;
/// `auto_output_filename`, gvdevice.c:84-115 — input filename + `.` + the
/// format spelling, `"noname.gv"` :91 for stdin; consumed at
/// gvdevice_initialize, gvdevice.c:126-141) is NOT ported: the reference
/// writes the bytes into `<input>.<fmt>` beside the input and leaves stdout
/// EMPTY, while the port keeps the M0 single-`-o` shape and prints to
/// stdout.  The pin asserts the content identity that survives (the file
/// the reference writes is byte-identical with the port's stdout) plus the
/// divergence itself; README's known-gaps carries the entry.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn o_flag_writes_the_auto_named_file() {
    let dir = std::env::temp_dir().join(format!(
        "graphviz-canvas-o-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let input = dir.join("in.gv");
    std::fs::write(&input, "digraph{a->b;}").expect("write input");

    // the input path is an ARGUMENT (C's `-O` names the output after it);
    // stdin stays empty
    let expected = run(
        &oracle(),
        &["-O", "-Tsvg", input.to_str().expect("utf8")],
        "",
    );
    // the reference's stdout is EMPTY — the bytes went into in.gv.svg
    assert!(
        expected.stdout.is_empty(),
        "reference -O should write the file, not stdout (got {} bytes)",
        expected.stdout.len()
    );
    // read it before the port runs: both write the same path
    let written = std::fs::read(dir.join("in.gv.svg")).expect("reference -O output file");
    let got = run(
        env!("CARGO_BIN_EXE_dot").as_ref(),
        &["-O", "-Tsvg", input.to_str().expect("utf8")],
        "",
    );
    assert_eq!(got.code, expected.code, "rc diverges for -O");
    assert!(
        got.stdout.is_empty(),
        "the port's -O writes the file, not stdout (got {} bytes)",
        got.stdout.len()
    );
    let mine = std::fs::read(dir.join("in.gv.svg")).expect("port -O output file");
    assert_eq!(
        String::from_utf8_lossy(&mine),
        String::from_utf8_lossy(&written),
        "the port's in.gv.svg must be byte-identical with the reference's"
    );
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

// ---------------------------------------------------------------------------
// record labels — the `flag` guard in `parse_reclbl` (shapes.c:3423)
// ---------------------------------------------------------------------------

/// An unterminated `{…}` group is a syntax error: C's `parse_reclbl` only
/// accepts EOF in the top-level call (`!*reclblp && !flag`), so `record_init`
/// raises `Error: bad label format {a|b`, re-parses the label as `\N`, draws
/// the fallback page and leaves rc 1.  Before the guard the port treated the
/// dangling group as closed (two fields, rc 0, a 59pt page).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_unterminated_group_is_a_bad_label_format() {
    pin_fmt("-Tsvg", "digraph{a[shape=record,label=\"{a|b\"]}");
}

/// The other syntax errors `parse_reclbl` reports — a stray `}` or `>`, a `<`
/// with no terminator, and a group mixed with text — all take the same
/// `\N` fallback, rc and stderr included.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_syntax_errors_fall_back_to_the_node_name() {
    for src in [
        "digraph{a[shape=record,label=\"a|b}\"]}",
        "digraph{a[shape=record,label=\"<a\"]}",
        "digraph{a[shape=record,label=\"{a{b}}\"]}",
    ] {
        pin_fmt("-Tsvg", src);
    }
}

// ---------------------------------------------------------------------------
// `splines=curved` — the centroid's bounding box
// ---------------------------------------------------------------------------

/// C's `clip_and_install` grows `GD_bb(agraphof(tail))`, which for an induced
/// component subgraph is the ROOT graph (splines.c:318); `get_centroid`
/// reads the COMPONENT's box (routespl.c:776).  Installing one edge must
/// therefore not move the box the next edge's bend is measured against.
/// Two components are required: a lone component is routed on the root, where
/// both boxes are the same object and the growth is legitimate.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn curved_centroid_keeps_the_component_box() {
    let src = "digraph G { graph [rankdir=LR nodesep=0] node [shape=point label=\"\"] \
               edge [fontsize=10] \
               _dot -> dot [arrowhead=dot label=dot] \
               dot -> dotdot [arrowhead=dotdot label=dotdot] \
               _dot -> odot [arrowhead=odot label=odot] \
               odot -> odotodot [arrowhead=odotodot label=odotodot] \
               x -> y }";
    let args = ["-Kneato", "-Gsplines=curved", "-Tsvg"];
    let expected = run(&oracle(), &args, src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
    assert_eq!(got.code, expected.code, "rc diverges for the curved pin");
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "curved stdout diverges from the oracle"
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
        "curved stderr diverges from the oracle"
    );
}

// ---------------------------------------------------------------------------
// `tailclip` / `headclip` — `common_init_edge`'s clip clear
// ---------------------------------------------------------------------------

/// `noClip` (utils.c:476-486) clears `ED_tail_port(e).clip` when the
/// attribute is declared, non-empty and does not mapbool to true
/// (utils.c:558-566).  The neato family builds its ports in
/// `RouterTables` rather than through dot's `common_init_edge`, so it needs
/// the same clear: without it `tailclip=false` still clipped the tail and
/// the path started on the box instead of at the node center.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn neato_honours_tailclip_and_headclip() {
    for (args, src) in [
        (["-Kneato", "-Tsvg"], "graph{node[shape=box];a--b[tailclip=false]}"),
        (["-Kneato", "-Tsvg"], "graph{node[shape=box];a--b[headclip=false]}"),
        (["-Kneato", "-Tsvg"], "graph{node[shape=box];a--b[tailclip=false headclip=false]}"),
        (["-Ksfdp", "-Tsvg"], "graph{node[shape=box];a--b[tailclip=false]}"),
        (["-Kfdp", "-Tsvg"], "graph{node[shape=box];a--b[headclip=false]}"),
        (["-Kneato", "-Tplain"], "graph{node[shape=box];a--b[tailclip=false]}"),
    ] {
        let expected = run(&oracle(), &args, src);
        let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
        assert_eq!(got.code, expected.code, "rc diverges for {args:?} {src:?}");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "stdout diverges for {args:?} {src:?}"
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&expected.stderr),
            "stderr diverges for {args:?} {src:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// `splines=ortho` — dotsplines.c:251's live `#ifdef ORTHO` block
// ---------------------------------------------------------------------------

/// The maze router (`lib/ortho`), the channel tracks and the ortho clip
/// (`sinfo.isOrtho` -> `arrowOrthoClip`), plus the labelled arm's
/// `setEdgeLabelPos` + `Orthogonal edges do not currently handle edge labels`
/// warning (ortho.c:1198-1201).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dot_splines_ortho_matches_the_oracle() {
    for src in [
        "digraph{a->b;b->c;c->a;}",
        "digraph{rankdir=LR;a->b;a->c;b->d;c->d;d->e;}",
        "digraph{node[shape=box];a->b;b->c;c->a;a->d;d->b;}",
        "digraph{a->b[label=x];b->c;c->a;}",
        "digraph{a->b[xlabel=x];b->c;c->a;}",
    ] {
        for args in [["-Gsplines=ortho", "-Tsvg"], ["-Gsplines=ortho", "-Tplain"]] {
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            assert_eq!(got.code, expected.code, "rc diverges for {args:?} {src:?}");
            assert_eq!(
                String::from_utf8_lossy(&got.stdout),
                String::from_utf8_lossy(&expected.stdout),
                "stdout diverges for {args:?} {src:?}"
            );
            assert_eq!(
                String::from_utf8_lossy(&got.stderr),
                String::from_utf8_lossy(&expected.stderr),
                "stderr diverges for {args:?} {src:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// nop2 edge `pos` reuse + the -Tdot attach for the nop family
// ---------------------------------------------------------------------------

/// `user_spline` (neatoinit.c:263-347): a 3n+1 `pos` is installed as the
/// edge's spline verbatim and `spline_edges_` skips the route
/// (`useEdges = Nop > 1`, neatosplines.c:592) — then `compute_bb` grows the
/// page over its points (utils.c:651-658) and `neato_translate` moves it by
/// `ll` (translateE).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_reuses_the_edge_pos_spline() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"0,0 24,0 48,0 72,0\"]; }";
    for f in ["-Tplain", "-Tdot", "-Tsvg"] {
        pin_args(&["-Knop2", f], g);
    }
}

/// The field-count rejection: `e,72,0 0,0 36,0 72,0` leaves 3 points after
/// the head anchor, so C warns `doesn't have 3n+1 points` once and routes
/// the edge instead (neatoinit.c:294-301).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_rejects_a_non_3n1_edge_pos() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,72,0 0,0 36,0 72,0\"]; }";
    for f in ["-Tplain", "-Tdot"] {
        pin_args(&["-Knop2", f], g);
    }
}

/// C's single `static atomic_flag warned` (neatoinit.c:271) guards both
/// messages: two malformed edges in one graph and a second graph on the
/// same input still print exactly one line.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_user_spline_warning_is_once_per_process() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             c [pos=\"144,0!\"]; a -> b [pos=\"junk\"]; \
             b -> c [pos=\"0,0 1,0\"]; } \
             digraph H { a [pos=\"0,0!\"]; b [pos=\"1,1!\"]; \
             a -> b [pos=\"a b c d\"]; }";
    pin_args(&["-Knop2", "-Tplain"], g);
}

/// `-Tdot`'s `attach_attrs` reads the placed records (`ND_coord`, `ED_spl`,
/// `GD_bb`); the nop engine leaves them to the render pass, so the writer
/// publishes the same geometry the -Tplain page carries — for both levels.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_placed_geometry() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; a -> b; }";
    for k in ["-Knop1", "-Knop2"] {
        pin_args(&[k, "-Tdot"], g);
    }
}

/// `user_spline`'s tail (`set_label(e, ED_label(e), "lp")`, neatoinit.c:334)
/// plus `translateE`: the edge `lp` is re-attached in the translated frame
/// (`36,10` + `27,18` = `63,28`) and the page grows to hold it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_dot_attaches_the_edge_lp() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"0,0 24,0 48,0 72,0\", label=\"x\", lp=\"36,10\"]; }";
    pin_args(&["-Knop2", "-Tdot"], g);
}

/// `output.c:309-313`: the node `xlp` rides the placed row the plain model
/// fills (`addXLabels`' node leg), so `-Tdot` attaches it for the nop family.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_node_xlp() {
    let g = "digraph G { a [pos=\"0,0!\", xlabel=\"NX\"]; b [pos=\"72,0!\"]; a -> b; }";
    pin_args(&["-Knop1", "-Tdot"], g);
}

/// `addXLabels`' head/tail legs (postproc.c:523-535): with no
/// `labelangle`/`labeldistance` the unset port labels are exterior labels
/// anchored at the spline's head/tail points, placed by the solver and
/// attached as `head_lp`/`tail_lp` — on both nop levels and both pipelines.
/// The `\L` escape reads `ED_label`'s text, which exists before the exterior
/// records are made (labels.c:519 vs 532-545).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_places_head_and_tail_labels() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
             a -> b [headlabel=\"H\", taillabel=\"T\"]; }";
    for args in [
        ["-Knop1", "-Tdot"],
        ["-Knop2", "-Tdot"],
        ["-Knop1", "-Tsvg"],
        ["-Knop2", "-Tsvg"],
        ["-Knop1", "-Tplain"],
    ] {
        pin_args(&args, g);
    }
    let sub = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
               a -> b [label=\"main\", headlabel=\"head \\L\", taillabel=\"tail \\L\"]; }";
    pin_args(&["-Knop1", "-Tdot"], sub);
    pin_args(&["-Knop1", "-Tsvg"], sub);
}

/// `makePortLabels` (splines.c:1203-1218) + `place_portlabel`
/// (splines.c:1314-1364): a declared `labelangle`/`labeldistance` places the
/// port labels at the spline end before `addXLabels` runs — but only when
/// `spline_edges0` runs.  With every edge carrying a user `pos` (`posEdges ==
/// AllEdges`, neatoinit.c:578-582) C skips the pass and the labels fall back
/// to the solver; with `SomeEdges` the pass runs and the reused spline is
/// port-placed too.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_port_labels_follow_labelangle() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
             a -> b [headlabel=\"H\", taillabel=\"T\", labelangle=45, labeldistance=2]; }";
    pin_args(&["-Knop1", "-Tdot"], g);
    pin_args(&["-Knop2", "-Tdot"], g);
    pin_args(&["-Knop1", "-Tsvg"], g);
    let all = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
               a -> b [pos=\"e,130,50 10,10 70,30 100,45 130,50\", \
               headlabel=\"H\", taillabel=\"T\", labelangle=45, labeldistance=2]; }";
    pin_args(&["-Knop2", "-Tdot"], all);
    pin_args(&["-Knop2", "-Tsvg"], all);
    let some = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; c [pos=\"0,216!\"]; \
                a -> b [pos=\"e,130,50 10,10 70,30 100,45 130,50\", \
                headlabel=\"H\", taillabel=\"T\", labelangle=45, labeldistance=2]; \
                a -> c [headlabel=\"H2\", taillabel=\"T2\", labelangle=45, labeldistance=2]; }";
    pin_args(&["-Knop2", "-Tdot"], some);
    pin_args(&["-Knop2", "-Tsvg"], some);
}

/// `user_spline`'s `set_label` tail (neatoinit.c:334-341): `head_lp`/`tail_lp`
/// (and the `xlp` the xlabel leg reads) position the exterior records before
/// `compute_bb`, so they ride the translate and skip `addXLabels` — only for
/// a parsed nop2 `pos` (neatoinit.c:371); `-Knop1` never reads `pos` and the
/// three attributes are ignored.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_head_lp_sets_the_exterior_labels() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
             a -> b [headlabel=\"H\", taillabel=\"T\", xlabel=\"X\", \
             head_lp=\"10,20\", tail_lp=\"30,40\", xlp=\"50,60\", \
             pos=\"e,130,50 10,10 70,30 100,45 130,50\"]; }";
    pin_args(&["-Knop2", "-Tdot"], g);
    pin_args(&["-Knop2", "-Tsvg"], g);
    pin_args(&["-Knop2", "-Tplain"], g);
    pin_args(&["-Knop1", "-Tdot"], g);
}

/// `addXLabels` treats a SET port label as an obstacle (`addLabelObj`,
/// postproc.c:509-517) while an unset one becomes a solver slot anchored on
/// its spline end; the four label kinds share one object array in C's
/// label/tail/head/xlabel order (postproc.c:477-546).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_port_labels_are_xlabel_obstacles() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"144,72!\"]; \
             a -> b [headlabel=\"H\", taillabel=\"T\", xlabel=\"X\", \
             head_lp=\"60,60\", tail_lp=\"80,40\", \
             pos=\"e,130,50 10,10 70,30 100,45 130,50\"]; }";
    pin_args(&["-Knop2", "-Tdot"], g);
    pin_args(&["-Knop2", "-Tsvg"], g);
}

/// `dfs`/`translateG` (neatoinit.c:455-475, neatosplines.c:975-987): a
/// cluster registers only when it declares a parseable `bb`; its box is that
/// value shifted by the root's `ll`, and `-Tdot` attaches it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_cluster_bb() {
    let g = "digraph G { subgraph cluster_0 { bb=\"0,0,100,50\"; \
             a [pos=\"10,10!\"]; b [pos=\"60,10!\"]; } }";
    pin_args(&["-Knop1", "-Tdot"], g);
    pin_args(&["-Knop1", "-Tplain"], g);
}

/// A registered cluster draws its box and label on the nop emit walk
/// (emit_view's emit_clusters, emit.c:3513-3515 + :3777-3947): the declared
/// bb translated/scaled with the drawing, the label placed by
/// place_graph_label (postproc.c:734-759) — TOP by default for a non-root
/// graph, labelloc/labeljust honored — and an lp-positioned one left where
/// the attribute put it.  Both nop levels.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_draws_registered_clusters() {
    let cases = [
        "digraph G { subgraph cluster_0 { bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; labelloc=b; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; labeljust=l; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; labeljust=r; labelloc=b; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; lp=\"20,30\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"hi\"; fontsize=8; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=<<b>hi</b>>; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=filled; color=lightgrey; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; peripheries=2; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        // nested, and a cluster hoisted out of a non-cluster subgraph
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,200,200\"; a [pos=\"20,20!\"]; subgraph cluster_b { label=\"B\"; bb=\"50,50,150,150\"; b [pos=\"80,80!\"]; } } }",
        "digraph G { subgraph outer { subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; } } }",
        // the label is not inherited from a root label set after the subgraph
        "digraph G { subgraph cluster_0 { bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } label=\"late\"; }",
    ];
    for src in cases {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
    // the scaled/translated box under ratio and size, and the -y page
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { ratio=2; subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; b [pos=\"80,80!\"]; a->b } }",
    );
    pin_args(
        &["-Knop2", "-Tsvg"],
        "digraph G { size=\"1,1\"; subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; b [pos=\"80,80!\"]; a->b } }",
    );
    pin_args(
        &["-y", "-Knop1", "-Tdot"],
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; } }",
    );
}

/// checkClusterStyle's stripped words plus emit.c:3867-3918's three draw
/// arms: `rounded` routes the box through round_corners
/// (C's AF corner order, a transparent pen when no periphery draws),
/// `striped` paints stripedBox's THIN_LINE stripe polygons
/// and then the plain unfilled box, and `radial` is a plain
/// fill unless the fillcolor is a color list (that stays the gradient
/// boundary).  `peripheries` now reads through late_int's
/// default/clamp, which also fixes the plain arm's `peripheries="junk"`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_cluster_styles_draw() {
    let cases = [
        // rounded: outline, filled, no periphery (both branches), penwidth,
        // dashes, peripheries=2
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,filled\"; fillcolor=yellow; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,filled\"; fillcolor=yellow; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; color=blue; penwidth=3; peripheries=2; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,dashed\"; color=blue; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        // striped: fractions, the last stripe closing on the box edge, the
        // THIN_LINE penwidth clamp both ways, no periphery, colorscheme
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;0.25:blue;0.25:green\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; penwidth=3; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; penwidth=0.3; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; colorscheme=accent3; fillcolor=\"/accent3/1:/accent3/2\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        // radial without a color list is just the filled box
        "digraph G { subgraph cluster_0 { label=\"A\"; style=radial; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=radial; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"radial,rounded\"; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,striped\"; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"striped,filled\"; fillcolor=\"red;0.3:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        // late_int peripheries: junk keeps the default, negative clamps to 0
        "digraph G { subgraph cluster_0 { label=\"A\"; style=filled; fillcolor=red; peripheries=\"junk\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=filled; fillcolor=red; peripheries=-1; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    ];
    for src in cases {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
    // parseSegs' two diagnostics: the malformed value is an ERROR (output
    // written, exit 1) whose AGCONTINUE "in cluster" line continues it; the
    // oversize warning glues the same line onto a Warning
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;x:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    );
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;0.8:blue;0.8\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    );
    // the same arms under the dot engine's own cluster boxes
    pin_args(
        &["-Tsvg"],
        "digraph G { subgraph cluster_a { label=\"A\"; style=rounded; a; b; a->b; } subgraph cluster_b { label=\"B\"; style=striped; fillcolor=\"red:blue\"; c; d; } }",
    );
}

/// `init_job_viewport`'s `viewport` read (emit.c:3394-3416) replaces the
/// page's view size, zoom and focus: the sscanf forms (two numbers, three
/// numbers, a quoted or bare node name, a focus pair), the `size` fit's Z
/// surviving a two-number spelling, and the whole page transform the svg
/// core derives from them (width/height, viewBox, translate, the background
/// box).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_viewport_transforms_the_page() {
    let body = "a [pos=\"0,0\"]; b [pos=\"120,40\"]; a -> b";
    let cases = [
        "100,100",
        "100,100,2",
        "100,100,2,10,20",
        "100,100,2,a",
        "100,100,2,'a'",
        "100,100,2,'a b'",
        "100,100,2,zzz",
        "100,100,2,a,5",
        "262",
        "junk",
        "",
        "inf,inf",
        "nan,nan",
        "-10,-10",
        "1e3,1e3,1e-3",
        "50,50,0",
    ];
    for v in cases {
        let src = format!("digraph{{viewport=\"{v}\"; {body}}}");
        pin_args(&["-Knop1", "-Tsvg"], &src);
        pin_args(&["-Knop2", "-Tsvg"], &src);
    }
    // the fit's Z survives a viewport that converts fewer than three numbers
    pin_args(
        &["-Knop1", "-Tsvg"],
        &format!("digraph{{size=\"1,1\"; viewport=\"100,100\"; {body}}}"),
    );
    pin_args(
        &["-Knop2", "-Tplain"],
        &format!("digraph{{size=\"1,1\"; viewport=\"100,100\"; {body}}}"),
    );
    // landscape, margins, centering, dpi and the dot engine
    for extra in ["rotate=90", "margin=\"0.5,0.5\"", "center=true", "dpi=96", "pad=0.2"] {
        pin_args(
            &["-Knop1", "-Tsvg"],
            &format!("digraph{{{extra}; viewport=\"120,80,2,10,20\"; {body}}}"),
        );
    }
    pin_args(
        &["-Tsvg"],
        "digraph G { viewport=\"120,80,1.5,10,20\"; label=\"T\"; subgraph cluster_a { label=\"A\"; a->b; } c->a; }",
    );
}

/// `setFill`'s gradient arm (shapes.c:2982-3000, emit.c:3857-3866,
/// htmltable.c:348-368) and the svg core's gradient writer
/// (gvrender_core_svg.c:559-646): the color-list grammar (fractions, extra
/// stops, malformed tails, schemes), linear and radial forms with
/// `gradientangle`, every fill site (node shapes, clusters, the canvas box,
/// HTML table/cell backgrounds), the `<defs>` id numbering (file-scope
/// counters, so a second graph continues them; the html label's pushed obj
/// state drops the object prefix), and the page transforms that carry them.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_gradient_fills_draw() {
    let cases = [
        // node shapes
        "digraph{a [style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [style=\"filled,radial\", fillcolor=\"red:blue\"]}",
        "digraph{a [shape=box, style=\"filled,rounded\", fillcolor=\"red:blue\"]}",
        "digraph{a [shape=box, style=\"filled,diagonals\", fillcolor=\"red:blue\"]}",
        "digraph{a [shape=hexagon, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [shape=doublecircle, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [peripheries=3, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [shape=record, style=filled, fillcolor=\"red:blue\", label=\"x|y\"]}",
        "digraph{a [shape=Mrecord, style=filled, fillcolor=\"red:blue\", label=\"x|y\"]}",
        "digraph{a [shape=note, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [shape=cylinder, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [shape=plaintext, style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [shape=point, fillcolor=\"red:blue\", style=filled]}",
        // the list grammar
        "digraph{a [style=filled, fillcolor=\"red;0.3:blue\"]}",
        "digraph{a [style=filled, fillcolor=\"red:blue;0.8\"]}",
        "digraph{a [style=filled, fillcolor=\"red;0.2:blue;0.3:green\"]}",
        "digraph{a [style=filled, fillcolor=\"red;x:blue\"]}",
        "digraph{a [style=filled, fillcolor=\"red:\"]}",
        "digraph{a [style=filled, fillcolor=\":blue\"]}",
        "digraph{a [style=filled, fillcolor=\"red:zzz\"]}",
        "digraph{a [style=filled, fillcolor=\"Red:BLUE\"]}",
        "digraph{a [style=filled, fillcolor=\"#ff000080:#0000ff40\"]}",
        "digraph{a [style=filled, fillcolor=\"transparent:blue\"]}",
        "digraph{a [style=filled, fillcolor=\"1:2\", colorscheme=set19]}",
        "digraph{a [style=filled, fillcolor=\"red:blue\", gradientangle=45]}",
        "digraph{a [style=\"filled,radial\", fillcolor=\"red:blue\", gradientangle=270]}",
        // clusters
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,rounded\"; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,radial\"; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; bgcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,striped\"; fillcolor=\"red;0.3:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; peripheries=0; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; subgraph cluster_b{style=\"filled,radial\"; fillcolor=\"green:yellow\"; y} x}}",
        // the canvas box
        "digraph{bgcolor=\"red:blue\"; a}",
        "digraph{bgcolor=\"red:blue\"; style=radial; a}",
        "digraph{bgcolor=\"red;0.6:blue\"; gradientangle=200; a}",
        "digraph{size=\"1,1\"; bgcolor=\"red:blue\"; a}",
        "digraph{rotate=90; bgcolor=\"red:blue\"; a}",
        // html backgrounds (the pushed obj state has no id)
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\" STYLE=\"RADIAL\" GRADIENTANGLE=\"45\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE><TR><TD BGCOLOR=\"red:blue\">x</TD><TD>y</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\" STYLE=\"ROUNDED\" BORDER=\"2\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD><TABLE BGCOLOR=\"green:yellow\"><TR><TD>z</TD></TR></TABLE></TD></TR></TABLE>>]}",
        "digraph{a -> b [headlabel=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{subgraph cluster_a{label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>; a}}",
        // the id counters run across objects and documents
        "digraph{bgcolor=\"red:blue\"; a [style=filled,fillcolor=\"red:blue\"]; b [style=\"filled,radial\",fillcolor=\"red:blue\"]; subgraph cluster_c{style=filled;fillcolor=\"red:blue\"; c [style=filled,fillcolor=\"red:blue\"]} a->b->c}",
        "digraph{a [style=filled, fillcolor=\"red:blue\"]}\ndigraph{b [style=filled, fillcolor=\"red:green\"]}",
        // the page transforms the defs ride on
        "digraph{size=\"1,1\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{margin=\"0.5,0.5\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{viewport=\"120,80,1.5,10,20\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{dpi=96; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{pad=0.2; a [style=filled,fillcolor=\"red:blue\"]}",
    ];
    for src in cases {
        pin_args(&["-Tsvg"], src);
    }
    // the nop pipelines take the same fill path
    for src in [
        "digraph{a [pos=\"0,0\", style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [pos=\"0,0\", style=\"filled,radial\", fillcolor=\"red:blue\", gradientangle=60]}",
        "digraph{a [pos=\"0,0\", shape=box, style=\"filled,rounded\", fillcolor=\"red:blue\"]}",
    ] {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
}

/// Two fill residues: §peripheries=0§ draws the penwidth-expanded outline C
/// overwrites into the base vertex pair (shapes.c:254-296, :3012-3015), and
/// an edge arrowhead fills with the edge's §fillcolor§ — which defaults to
/// the pen (§fillcolor = late_nnstring(e, E_fillcolor, color)§,
/// emit.c:2412-2416) — rather than with the pen alone.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_zero_periphery_and_arrow_fill() {
    for shape in [
        "ellipse", "circle", "box", "hexagon", "doublecircle", "point", "plaintext", "record",
        // the cylinder's repeated Bézier control points exercise the
        // bisector walk's "same point keeps the offset" rule
        "cylinder",
    ] {
        for p in ["0", "1", "2", "3"] {
            for fill in ["red", "\"red:blue\""] {
                pin_args(
                    &["-Tsvg"],
                    &format!("digraph{{a [shape={shape}, peripheries={p}, style=filled, fillcolor={fill}]}}"),
                );
            }
        }
    }
    // a penwidth widens the outline the zero-periphery node draws
    for pw in ["0", "0.5", "3"] {
        pin_args(
            &["-Tsvg"],
            &format!("digraph{{a [peripheries=0, penwidth={pw}, style=filled, fillcolor=red]}}"),
        );
    }
    for arrow in ["normal", "inv", "dot", "box", "diamond", "crow", "tee", "vee"] {
        for extra in ["", "style=filled, ", "fillcolor=green, ", "color=blue, fillcolor=green, "] {
            pin_args(
                &["-Tsvg"],
                &format!("digraph{{a->b [{extra}arrowhead={arrow}]}}"),
            );
            pin_args(
                &["-Tsvg"],
                &format!("digraph{{a->b [{extra}arrowtail={arrow}, dir=both]}}"),
            );
        }
    }
    pin_args(&["-Tsvg"], "digraph{a->a [style=filled, fillcolor=\"red:blue\"]}");
    pin_args(&["-Tsvg"], "digraph{a->b [color=\"red:blue\", fillcolor=green]}");
}

/// rec_attach_bb (output.c:229-252) walks GD_clust: the box plus, for a
/// labeled cluster, lp/lwidth/lheight from the do_graph_label record
/// place_graph_label positioned.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_cluster_labels_enter_the_attach() {
    for src in [
        "digraph G { subgraph cluster_0 { label=\"c\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"c\"; labelloc=b; labeljust=r; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"c\"; lp=\"5,5\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,200,200\"; a [pos=\"20,20!\"]; subgraph cluster_b { label=\"B\"; bb=\"50,50,150,150\"; b [pos=\"80,80!\"]; } } }",
    ] {
        pin_args(&["-Knop1", "-Tdot"], src);
        pin_args(&["-Knop2", "-Tdot"], src);
        pin_args(&["-Knop1", "-Tplain"], src);
    }
}

/// nop_init_graphs' root arm (neatoinit.c:483-488): a declared lp sets the
/// root label's position and marks it placed, so compute_bb folds its box
/// into the page (utils.c:698-700), translateG/scaleBB move it with the
/// drawing, and gv_postprocess neither grows the box nor re-places it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_root_lp_places_the_graph_label() {
    for src in [
        "digraph G { label=\"root\"; lp=\"10,20\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"0,0\"; a [pos=\"50,50!\"]; }",
        "digraph G { label=\"root\"; lp=\"100,100\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"0,-100\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"10,20\"; subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; } }",
        // no label -> the lp is inert (C gates on GD_label(g))
        "digraph G { lp=\"10,20\"; a [pos=\"10,10!\"]; }",
        // a value that does not parse leaves the label at the bottom
        "digraph G { label=\"root\"; lp=\"junk\"; a [pos=\"10,10!\"]; }",
    ] {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop1", "-Tdot"], src);
        pin_args(&["-Knop1", "-Tplain"], src);
    }
}

/// do_graph_label(subg) for each registered cluster runs inside
/// nop_init_graphs, after scan_graph's node records and before
/// nop_init_edges — so the cluster's font-metrics notice lands between the
/// node labels' and the edge labels'.  A failed layout returns -1 before the
/// call, so no cluster notice prints at all.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_cluster_label_metrics_follow_the_node_records() {
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { label=\"root\"; fontname=\"NoSuchRoot\"; subgraph cluster_a { label=\"cl\"; fontname=\"NoSuchClust\"; bb=\"0,0,100,100\"; a [pos=\"10,10!\", label=\"n\", fontname=\"NoSuchNode\"]; } }",
    );
    pin_args(
        &["-Knop2", "-Tplain"],
        "digraph G { subgraph cluster_a { label=\"cl\"; fontname=\"NoSuchClust\"; bb=\"0,0,100,100\"; a [pos=\"10,10!\"]; } }",
    );
    // the failed layout: no cluster label is built, so no notice
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_a { label=\"cl\"; fontname=\"NoSuchClust\"; bb=\"0,0,100,100\"; a [pos=\"10,10!\"]; b; } }",
    );
}

/// addClusterObj (postproc.c:371-386): a SET cluster label is an obstacle for
/// the xlabel solver, added post-order over the cluster tree.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_cluster_labels_are_xlabel_obstacles() {
    for src in [
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,300,200\"; a [pos=\"20,20!\", xlabel=\"aa\"]; b [pos=\"200,150!\", xlabel=\"bb\"]; a->b [label=\"e\", xlabel=\"ex\"]; } }",
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,300,300\"; a [pos=\"20,20!\", xlabel=\"aa\"]; subgraph cluster_b { label=\"B\"; bb=\"100,100,250,250\"; b [pos=\"150,150!\", xlabel=\"bb\"]; } } }",
    ] {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
        pin_args(&["-Knop1", "-Tplain"], src);
    }
}

/// `arrow_length`'s `Arrowtypes` table walk (arrows.c:253-283) is the whole
/// per-type set — `normal`, `crow`, `tee`, `box`, `diamond`, `dot`,
/// `curve`, `gap` — each with its own penwidth term (`tee`'s two
/// `polygon_extend_over_polyline` quirk included), so every spelling in
/// `Arrownames` clips the routed spline identically, on both sides of the
/// edge (`dir=both`), and in a self arc.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_clips_every_arrow_type() {
    for name in [
        "normal", "crow", "tee", "box", "diamond", "dot", "curve", "none", "inv", "vee",
        "pen", "empty", "mpty", "icurve", "invempty", "odot", "obox", "odiamond", "onormal",
        "otee", "ocrow", "ocurve", "ediamond", "ltee", "rtee", "lcrow", "rcrow", "halfopen",
    ] {
        let g = format!(
            "digraph G {{ a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; \
             a -> b [arrowhead={name}, arrowtail={name}, dir=both]; \
             b -> b [arrowhead={name}]; }}"
        );
        pin_args(&["-Knop1", "-Tplain"], &g);
        pin_args(&["-Knop1", "-Tdot"], &g);
    }
}

/// The `ARR_MOD_INV` arm overlaps the *tip* by the length at which the arrow's
/// width equals the penwidth (`arrow_length_normal`, arrows.c:1216-1221);
/// the non-INV arm uses `penwidth/2` at the base.  Probed: `inv` pulls the
/// stem to x=0.78541 where `normal` stops at 0.81849 on the same edge.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_inv_arrow_uses_the_tip_overlap() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [arrowhead=inv]; }";
    pin_args(&["-Knop1", "-Tplain"], g);
    pin_args(&["-Knop1", "-Tdot"], g);
}

/// An unknown spelling keeps the slots matched so far and warns
/// `Warning: Arrow type "<rest>" unknown - ignoring` on stderr
/// (arrows.c:206) — stdout still carries the clipped spline.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_unknown_arrow_name_warns_and_renders() {
    for value in ["dotdot", "zzz", "normal junk", "dot normal", "none normal"] {
        let g = format!(
            "digraph G {{ a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; \
             a -> b [arrowhead=\"{value}\"]; }}"
        );
        pin_args(&["-Knop1", "-Tplain"], &g);
        pin_args(&["-Knop1", "-Tdot"], &g);
    }
}

/// The reference SIGABRTs (`full_base_width > 0` in `arrow_length_crow`,
/// arrows.c:1353) on `crow` with `penwidth=0`: a Graphviz crash, out of the
/// byte contract, so the port renders.  Pinned as the reference's shape only
/// (rc 134, empty stdout) so a future C change is noticed.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_crow_penwidth_zero_is_a_reference_abort() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; \
             a -> b [arrowhead=crow, penwidth=0]; }";
    let expected = run(&oracle(), &["-Knop1", "-Tplain"], g);
    // SIGABRT kills the process, so `status.code()` is None (the shell
    // reports 134 = 128 + 6)
    assert_eq!(expected.code, None, "reference must abort on SIGABRT");
    assert!(expected.stdout.is_empty(), "reference must write no bytes");
}

/// `adjustNodes` (adjust.c:999) runs `normalize`, `simpleScale` and the
/// overlap solvers before `compute_bb`, so under `-Knop1` every node
/// position (and therefore the page) depends on it.  The nop path now uses
/// the same `layout::neato::adjust` port the placed engines do, so every
/// implemented mode is byte-identical.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_applies_the_overlap_adjustment() {
    // overlapping nodes: a 3x3 grid packed into 12pt
    let body = "a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; c [pos=\"20,0!\"]; \
                d [pos=\"0,10!\"]; e [pos=\"10,10!\"]; f [pos=\"20,10!\"]; \
                g [pos=\"0,20!\"]; h [pos=\"10,20!\"]; i [pos=\"20,20!\"]; \
                a -> b; b -> c; a -> d; d -> e; e -> f; b -> e; e -> h; h -> i";
    for mode in [
        "false", "voronoi", "scale", "compress", "scalexy", "ipsep", "oscale", "true",
    ] {
        let g = format!("digraph G {{ overlap={mode}; {body} }}");
        pin_args(&["-Knop1", "-Tplain"], &g);
        pin_args(&["-Knop1", "-Tdot"], &g);
    }
    // sep/esep/voro_margin feed the polygon expansion
    for extra in ["sep=3", "esep=+4,2", "voro_margin=0.3"] {
        let g = format!("digraph G {{ overlap=false; {extra}; {body} }}");
        pin_args(&["-Knop1", "-Tplain"], &g);
    }
}

/// `normalize` (adjust.c:722-764) and `simpleScale` (adjust.c:870-894) run
/// BEFORE the mode is consulted, so they apply under the default `overlap`
/// too: the first node moves to the origin, the drawing rotates, and every
/// position scales.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_applies_normalize_and_scale() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]; \
                a -> b; b -> c; a -> c";
    for extra in ["normalize=45", "normalize=true", "normalize=-90", "scale=2", "scale=2,3"] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        pin_args(&["-Knop1", "-Tplain"], &g);
        pin_args(&["-Knop1", "-Tdot"], &g);
    }
}

/// `init_nop(g, 1)` is the nop branch's only call and the adjust is gated on
/// `Nop == 1` inside it (neatoinit.c:539), so `-Knop2` ignores the
/// attribute entirely — no movement and no mode warning.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_ignores_the_adjustment() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; c [pos=\"20,10!\"]; a -> b; b -> c";
    for extra in ["overlap=false", "overlap=prism", "scale=2", "normalize=45"] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        pin_args(&["-Knop2", "-Tplain"], &g);
        pin_args(&["-Knop2", "-Tdot"], &g);
    }
}

/// The mode parse warns on stderr at raise time (`Overlap value "prism"
/// unsupported - ignored`, `Unrecognized overlap value "bogus" - using
/// false`) and returns before it for fewer than two nodes (adjust.c:990).
/// A layout that never placed (a missing `pos`) returns from `init_nop`
/// before the adjust (neatoinit.c:527-533) and renders without a warning.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_overlap_warnings_follow_the_c_order() {
    let two = "digraph G { a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; a -> b }";
    for extra in ["overlap=prism", "overlap=prism0", "overlap=bogus", "overlap=scale=2"] {
        pin_args(&["-Knop1", "-Tplain"], &format!("digraph G {{ {extra}; a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; a -> b }}"));
    }
    // one node: the early return precedes the parse, so no warning
    pin_args(&["-Knop1", "-Tplain"], "digraph G { overlap=prism; a [pos=\"0,0!\"] }");
    // failed layout: no adjustment, no warning
    pin_args(&["-Knop1", "-Tplain"], "digraph G { overlap=prism; a; b; a -> b }");
    let _ = two;
}

/// The emit-side svg path runs the same `adjustNodes` the -Tplain model
/// does (init_nop's `Nop == 1` slot), so an attribute that moves a node
/// moves it here too instead of being refused; `Nop == 2` never reaches the
/// call, so the same attributes are inert there.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_svg_applies_the_adjustment() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; c [pos=\"3,2!\"]; a -> b; b -> c";
    for extra in [
        "overlap=false",
        "overlap=true",
        "overlap=voronoi",
        "overlap=scale",
        "overlap=compress",
        "overlap=ortho",
        "overlap=orthoxy",
        "overlap=portho",
        "overlap=porthoxy",
        "normalize=45",
        "scale=2",
        "overlap=voronoi; normalize=30; scale=1.5",
    ] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        pin_args(&["-Knop1", "-Tsvg"], &g);
    }
    for extra in ["overlap=voronoi", "normalize=45", "scale=2"] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        pin_args(&["-Knop2", "-Tsvg"], &g);
    }
}

/// `_neato_set_aspect` (neatosplines.c:1019-1102): `setRatio`'s
/// `R_FILL`/`R_EXPAND`/`R_VALUE` arms (input.c:578-598) plus the `size`
/// target (getdoubles2ptf, input.c:476-501).  `init_nop(g, 1)` runs it for
/// both nop levels, after `compute_bb` and before the splines are routed,
/// so the nodes, the page and the re-routed splines all carry the scale.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_applies_the_ratio_aspect() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]; \
                a -> b; b -> c; a -> c";
    for extra in [
        "ratio=2",
        "ratio=0.5",
        "ratio=1",
        "ratio=fill; size=\"4,3\"",
        "ratio=expand; size=\"9,9\"",
        "ratio=fill",
        "ratio=expand",
        "ratio=auto",
        "ratio=compress",
        "ratio=bogus",
        "size=\"4,3\"",
        "ratio=2; size=\"10,2\"",
    ] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain"], &g);
            pin_args(&[eng, "-Tdot"], &g);
            pin_args(&[eng, "-Tsvg"], &g);
        }
    }
}

/// A `ratio` shift makes `init_nop` drop every user spline
/// (`freeEdgeInfo`, neatoinit.c:578-582) and re-route it.  The `ED_label`
/// survives: C frees it without clearing the pointer, so the `scaleEdge`
/// scaling and `set` stay in the dangling block and `attach_attrs` prints
/// them — the port keeps the same bytes.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_ratio_drops_the_user_spline_but_keeps_the_label() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,64,0 10,0 30,6 40,-6 54,0\", label=\"hi\", lp=\"100,100\"] }";
    pin_args(&["-Knop2", "-Tdot"], g);
    // without the label the plain writer survives; with it the reference
    // crashes (see the pin below)
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,64,0 10,0 30,6 40,-6 54,0\"] }";
    for extra in ["-Gratio=2", "-Gratio=fill -Gsize=4,3", "-Gratio=2 -Gnotranslate=true"] {
        pin_args(&["-Knop2", "-Tplain", extra], g);
        pin_args(&["-Knop2", "-Tdot", extra], g);
    }
}

/// `notranslate` gates the outer `neato_translate` (neatoinit.c:520) but not
/// the one inside `_neato_set_aspect`, so a ratio drawing still moves to the
/// origin while the nodes keep their attribute positions.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_notranslate_is_gated_but_the_aspect_translate_is_not() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; a -> b }";
    for extra in ["-Gnotranslate=true", "-Gratio=2 -Gnotranslate=true"] {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain", extra], g);
            pin_args(&[eng, "-Tdot", extra], g);
            pin_args(&[eng, "-Tsvg", extra], g);
        }
    }
}

/// The reference SIGSEGVs on `-Tplain`/`-Tplain-ext`/`-Tsvg` for a nop2
/// graph with a user edge spline, an edge label and a `ratio` shift: the
/// renderer reads `ED_label(e)->text` after `freeEdgeInfo` freed it (the
/// tcache next-pointer lands on the `text` field).  A Graphviz
/// use-after-free, out of the byte contract; the port renders.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_ratio_with_a_user_spline_label_is_a_reference_crash() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,64,0 10,0 30,6 40,-6 54,0\", label=\"hi\", lp=\"30,20\"] }";
    for fmt in ["-Tplain", "-Tplain-ext", "-Tsvg"] {
        let expected = run(&oracle(), &["-Knop2", fmt, "-Gratio=2"], g);
        assert_eq!(
            expected.code, None,
            "{fmt}: reference must abort on SIGSEGV, got {:?}",
            expected.code
        );
        assert!(expected.stdout.is_empty(), "{fmt}: reference wrote bytes");
    }
}

/// `do_graph_label` (input.c:830-874) builds the root label at graph init and
/// `gv_postprocess` (postproc.c:617-660) grows `GD_bb` by its PAD'd dimen
/// (`XPAD += 4*GAP`, `YPAD += 2*GAP`, GAP = 4) and centres it
/// (`place_root_label`, postproc.c:180-200).  `emit_graph` draws it right
/// after the background (emit.c:3653).  The ROOT defaults to
/// `LABEL_AT_BOTTOM`; `labelloc=t` selects TOP and `labeljust` l/r add
/// LEFT/RIGHT (const.h:175-178).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_places_the_root_graph_label() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; a -> b";
    for extra in [
        "label=\"hi\"",
        "label=\"hi\"; labelloc=t",
        "label=\"hi\"; labelloc=b",
        "label=\"hi\"; labeljust=l",
        "label=\"hi\"; labeljust=r",
        "label=\"hi\"; labelloc=t; labeljust=l",
        "label=\"a very long graph label indeed\"",
        "label=\"\"; labelloc=t",
        "label=\"\\G\"",
        "label=\"<b>hi</b>\"",
        "label=\"x\"; fontsize=30",
        "label=\"x\"; fontname=\"Courier\"",
        "label=\"line1\\nline2\"",
    ] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain"], &g);
            pin_args(&[eng, "-Tdot"], &g);
            pin_args(&[eng, "-Tsvg"], &g);
        }
    }
}

/// `do_graph_label` runs in `init_graph` (input.c:711) before the engine
/// sizes any node label, so the root's `no hard-coded metrics` notice
/// precedes every node label's on stderr.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn graph_label_metrics_warning_precedes_node_labels() {
    let g = "digraph G { label=\"hi\"; \n             a [pos=\"0,0!\", fontname=\"NoSuchFont\"]; \n             b [pos=\"72,0!\", fontname=\"OtherFont\"]; a -> b }";
    for eng in ["-Knop1", "-Knop2"] {
        pin_args(&[eng, "-Tplain"], g);
        pin_args(&[eng, "-Tsvg"], g);
    }
}

/// `set_record_rects` (output.c:213-227): the nop `-Tdot` attach prints each
/// record field's `rects` as `f->b.LL + ND_coord`, `%.5g` per coordinate,
/// gated on `ND_shape(n)->name == "record"`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_attach_emits_record_rects() {
    let g = "digraph G { \n             a [pos=\"0,0!\", shape=record, label=\"<l>left|<r>right\"]; \n             b [pos=\"72,0!\"]; a -> b }";
    for eng in ["-Knop1", "-Knop2"] {
        pin_args(&[eng, "-Tdot"], g);
    }
}

/// A failed `init_nop` (a node without `pos`) returns -1 before
/// `gv_postprocess` and before the emit walk's label records, so C still
/// renders the degenerate page: every `ND_coord` at the origin, `GD_bb` at
/// (0,0)-(0,0), the root label at its calloc'd (0,0), and no cluster /
/// exterior-label geometry.  The port refuses none of it on that arm.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_failure_page_still_draws_the_root_label() {
    let g = "digraph G { label=\"hi\"; labelloc=t; a; b; \n             a -> b [headlabel=\"x\", taillabel=\"y\"] }";
    for eng in ["-Knop1", "-Knop2"] {
        pin_args(&[eng, "-Tsvg"], g);
        pin_args(&[eng, "-Tdot"], g);
        pin_args(&[eng, "-Tplain"], g);
    }
}

/// `addXLabels` (postproc.c:399-583): the nop family's node `xlabel` and
/// edge `xlabel` legs are ported on both pipelines - the object array
/// (node boxes, set-label obstacles, midpoint anchors for unset edge labels),
/// the shared `common::xlabel::place_labels` solver, the `xlp` attach
/// (output.c:309-313, :382-386) and `forcelabels`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_places_node_and_edge_xlabels() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]";
    for g in [
        format!("digraph G {{ {body}; a [xlabel=\"nx\"]; a->b; b->c [xlabel=\"ex\"] }}"),
        format!("digraph G {{ {body}; a [xlabel=\"<b>hx</b>\"]; a->b [xlabel=\"<i>ey</i>\"] }}"),
        format!("digraph G {{ forcelabels=false; {body}; a [xlabel=\"nx\"]; a->b [xlabel=\"ex\"] }}"),
        format!("digraph G {{ {body}; a->b [label=\"only\", lp=\"40,30\"] }}"),
        format!("digraph G {{ splines=none; {body}; a->b [label=\"l\"] }}"),
        format!("digraph G {{ {body}; a [xlabel=\"x\"]; a->a [xlabel=\"self\"] }}"),
    ] {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain"], &g);
            pin_args(&[eng, "-Tdot"], &g);
            pin_args(&[eng, "-Tsvg"], &g);
        }
    }
}

/// `-Tplain-ext` is `write_plain(job, g, job, true)` (output.c:129): the
/// same page as `-Tplain` with each edge endpoint's raw `tailport`/
/// `headport` appended (`writenodeandport`, output.c:110-127).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn plain_ext_appends_the_endpoint_ports() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]";
    for g in [
        format!("digraph G {{ {body}; a->b; b->c }}"),
        format!("digraph G {{ {body}; a->b [tailport=e, headport=w] }}"),
        format!("digraph G {{ {body}; a->b [tailport=\"n:s\", headport=\"s:n\"] }}"),
        format!("digraph G {{ {body}; a->b [tailport=\"\"]; b->c [headport=\"x\"] }}"),
        format!("digraph G {{ {body}; a [shape=record, label=\"<p>1|<q>2\"]; a:p -> b [tailport=p] }}"),
        format!("digraph G {{ {body}; a->b [label=\"L\"]; b->c [xlabel=\"X\"] }}"),
        format!("digraph G {{ {body}; a->a [tailport=n] }}"),
    ] {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain-ext"], &g);
        }
    }
}
/// initObjMapData / initMapData (emit.c:163-197, :320-341), the anchor
/// placement in emit_graph / emit_clusters / the node gencodes, and
/// svg_print_id_class (gvrender_core_svg.c:98-114): the root label's
/// GD_label text (an HTML table body's literal `<TABLE>`) as the default
/// tooltip, tooltip preprocessing (charset + interpretCRNL) before the
/// object substitution, the root `id` prefix on every non-root object id,
/// the cluster anchors that inherit the nearest ancestor's map attributes,
/// the node xlabel outside the shape's anchor, and the `class` tail on every
/// object group.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_map_data_and_anchors_draw() {
    let cases = [
        // the root: GD_label text, tooltip preprocessing, substitution
        "digraph{URL=\"u\"; label=<<TABLE><TR><TD>x</TD></TR></TABLE>>; a}",
        "digraph{URL=\"u\"; label=<<B>a&amp;b</B>>; a}",
        "digraph{URL=\"u\"; label=\"a&amp;b\"; a}",
        "digraph{URL=\"u\"; label=\"L\"; tooltip=\"x\\ny\"; a}",
        "digraph{URL=\"u\\G\"; target=\"t\\L\"; label=\"L\"; a}",
        "digraph{URL=\"u\"; tooltip=\"t\\G\"; label=\"L\"; a}",
        "digraph{tooltip=\"t&amp;q\"; a}",
        // the root id prefix reaches every non-root object
        "digraph{URL=\"u\"; label=\"L\"; id=\"foo\"; a}",
        "digraph{id=\"foo\"; subgraph cluster_c {b} a}",
        "digraph{id=\"foo\\G\"; a->b}",
        "digraph{id=\"f\\L\"; label=\"L\"; a}",
        "digraph{id=\"foo\"; subgraph cluster_c { id=\"bar\"; b } a}",
        // cluster anchors: inherited href/tooltip/target, own id, nesting
        "digraph{URL=\"u\"; label=\"L\"; subgraph cluster_c {label=\"C\"; b} a}",
        "digraph{URL=\"u\"; subgraph cluster_c {subgraph cluster_d {label=\"D\"; b}} a}",
        "digraph{subgraph cluster_c {URL=\"v\"; label=\"C\"; b} a}",
        "digraph{subgraph cluster_c {tooltip=\"t&amp;x\\nz\"; label=\"C\"; b} a}",
        "digraph{subgraph cluster_c {label=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>; b} a}",
        "digraph{URL=\"u\"; subgraph cluster_c { href=\"\"; label=\"A\"; c } d}",
        // node / edge tooltips and ids
        "digraph{a[URL=\"u\"; tooltip=\"a&amp;b\"]; b}",
        "digraph{a[URL=\"u\"; tooltip=\"x\\ny\"]; b}",
        "digraph{a[URL=\"u\"; id=\"n1\"]; b}",
        "digraph{a->b[URL=\"u\"; edgetooltip=\"e&amp;t\"; headlabel=\"H\"]}",
        "digraph{a->b[URL=\"u\"; labeltooltip=\"l\\nz\"; taillabel=\"T\"]}",
        "digraph{a->b[URL=\"u\"; label=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>]}",
        // the node xlabel sits outside the shape's anchor
        "digraph{a[URL=\"u\"; xlabel=\"X\"]}",
        "digraph{a[URL=\"u\"; xlabel=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>]}",
        // the substitution escapes a graph object resolves differently
        "digraph{id=\"x\\N\"; z; y}",
        "digraph{id=\"x\\E\"; a->b}",
        "digraph{id=\"x\\L\"; label=\"L\"; a}",
        "digraph{label=\"a\\Eb\"; a}",
        "digraph{URL=\"a\\Eb\"; label=\"L\"; subgraph cluster_c{label=\"C\"; b} a}",
        // the class attribute tail
        "digraph{class=\"g\"; a[class=\"n\"]; a->b[class=\"e\"]}",
        "digraph{class=\"g\"; subgraph cluster_c {b} a}",
        "digraph{class=\"a&amp;b\"; a}",
    ];
    for src in cases {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tsvg"], src);
        }
    }
    // the dot engine's emit path carries the same map data
    pin_args(
        &["-Tsvg"],
        "digraph{URL=\"u\"; id=\"foo\"; class=\"g\"; label=<<TABLE><TR><TD HREF=\"cu\">x</TD></TR></TABLE>>; a [xlabel=\"X\"]; a->b [tooltip=\"t&amp;q\"]}",
    );
    // the map data is engine-blind: the same page from a non-dot layout
    pin_args(
        &["-Kneato", "-Tsvg"],
        "digraph{URL=\"u\"; label=\"L\"; subgraph cluster_c {label=\"C\"; b} a}",
    );
}

/// expat's attribute-value normalization (htmllex.c:1050-1080 hands each tag
/// to XML_Parse): before the element callbacks run, the five predefined XML
/// entities and numeric character references are substituted in every
/// attribute value, so `HREF="a&amp;b"` reaches hreffn as `a&b` and the SVG
/// anchor prints `xlink:href="a&amp;b"` — not `a&amp;amp;b`.  The
/// substitution is a single left-to-right pass (`&#x26;#38;` becomes the
/// literal `&#38;`), literal newlines/tabs were already folded to spaces by
/// the value scan, character references keep their character (`&#xD;` stays
/// a CR, `&#9;` a tab), a character reference produces UTF-8 bytes whatever
/// the input charset, and an undefined name stays a parse error (both
/// binaries exit 1 with the same diagnostic).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_map_attributes_decode_entities() {
    let cases = [
        // table / TD / inline-element map attributes over the XML five
        "digraph{a[label=<<TABLE TOOLTIP=\"a&amp;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&#x26;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&lt;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&quot;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE HREF=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE ID=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TITLE=\"a&amp;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B TITLE=\"a&#38;b\">x</B>>]}",
        // the UTF-8 output of a character reference
        "digraph{a[label=<<TABLE HREF=\"\u{e9}\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"\u{e9}\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"&#233;\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"&#xe9;\"><TR><TD>x</TD></TR></TABLE>>]}",
        // the anchor attributes on the TD that carries the href
        "digraph{a[label=<<TABLE><TR><TD HREF=\"a&amp;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TARGET=\"a&amp;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD ID=\"a&amp;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TOOLTIP=\"a&#38;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE HREF=\"a&amp;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B HREF=\"a&amp;b\">q</B>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"a&amp;amp;b\">x</TD></TR></TABLE>>]}",
        // tooltips still run interpretCRNL after the substitution
        "digraph{a[label=<<TABLE TOOLTIP=\"t&amp;q\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TOOLTIP=\"t\\nq\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"t&amp;q\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TARGET=\"tg\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B HREF=\"u\" TOOLTIP=\"t\\G\">q</B>>]}",
        "digraph{a[URL=\"v\"; label=<<B HREF=\"u\">q</B>>]}",
        // the substitution is one pass, and the character survives raw
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&#x26;#38;\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"a&#xD;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"a&#9;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&apos;q&apos;\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&amp;&lt;&gt;&quot;&apos;\">x</TD></TR></TABLE>>]}",
        // a character reference is UTF-8 even under a single-byte charset,
        // while a literal byte went through latin1ToUTF8 first
        "digraph{charset=\"latin1\"; a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&#233;\">x</TD></TR></TABLE>>]}",
        "digraph{charset=\"latin1\"; a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"\u{e9}\">x</TD></TR></TABLE>>]}",
    ];
    for src in cases {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tsvg"], src);
        }
    }
    // the dot engine's html lexer is the same code
    pin_args(
        &["-Tsvg"],
        "digraph{a[label=<<TABLE HREF=\"a&amp;b\" TOOLTIP=\"&#38;q\"><TR><TD TARGET=\"t&amp;t\">x</TD></TR></TABLE>>]}",
    );
    // an undefined entity name is still a parse error after the substitution
    // pass is added.  Pinned on the dot engine only: the nop path's engine leg
    // and render leg both parse a node label, so the same diagnostic prints
    // twice there (DEV-023).
    pin_args(
        &["-Tsvg"],
        "digraph{a[label=<<TABLE TOOLTIP=\"a&bogus;b\"><TR><TD>x</TD></TR></TABLE>>]}",
    );
}


/// `latin1ToUTF8` (utils.c:1260-1288) is the LABEL converter, not expat's
/// ISO-8859-1 decoder: it translates `&entity;` through `htmlEntity` before
/// widening, so a `tooltip`/`label` entity under `charset=latin1` reaches the
/// renderer as one character (the pre-fix port emitted `a&amp;amp;b`).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn latin1_label_converter_translates_entities() {
    let cases = [
        "digraph G { n1 [tooltip=\"a&amp;b\"] }",
        "digraph G { graph [charset=latin1]; n1 [tooltip=\"a&amp;b\"] }",
        "digraph G { graph [charset=utf-8]; n1 [tooltip=\"a&amp;b\"] }",
        "digraph G { n1 [tooltip=\"a&b\"] }",
        "digraph G { graph [charset=latin1]; n1 [label=\"&#233;\"] }",
        "digraph G { n1 [label=\"&#233;\"] }",
        "digraph G { graph [charset=latin1]; n1 [label=\"a&#38;b\"]; n1 -> n0 [label=\"&#233;\"] }",
    ];
    // SVG only: `-Tplain` prints the label text through a buffer C does not
    // terminate, so a non-ASCII label under `charset=latin1` reads
    // uninitialized memory there (two reference runs differ — outside the
    // byte contract, the REF_NONDET class).
    for src in cases {
        pin_args(&["-Tsvg"], src);
    }
}
