//! The render-canvas attribute wave (round 2 of the margin-fix brief): the
use std::io::Write;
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
fn pad_half_inch_expands_the_job_box() {
    pin_svg("digraph{pad=0.5; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_per_axis() {
    pin_svg("digraph{pad=\"0.5,1\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_and_margin_compose() {
    pin_svg("digraph{pad=0.5; margin=0.5; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_zero_removes_the_default() {
    pin_svg("digraph{pad=0; a->b;}");
    pin_svg("digraph{pad=\"0,0\"; a->b;}");
    pin_svg("digraph{a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_negative_shrinks_the_job_box() {
    pin_svg("digraph{pad=-1; a->b;}");
    pin_svg("digraph{pad=-1; margin=-1; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_parse_corners() {
    pin_svg("digraph{pad=abc; a->b;}");
    pin_svg("digraph{pad=\"1x,2\"; a->b;}");
    pin_svg("digraph{pad=\"0.5,\"; a->b;}");
    pin_svg("digraph{pad=\",-3\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pad_moves_the_size_fit_and_composes() {
    pin_svg("digraph{pad=0.5; size=\"1,1\"; a->b;}");
    pin_svg("digraph{pad=0.5; rotate=90; a->b;}");
    pin_svg("digraph{pad=0.5; size=\"1,1\"; margin=0.5; center=true; a->b;}");
    pin_svg("digraph{pad=3; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_invalid_warns_stdout_unchanged() {
    pin_svg("digraph{pagedir=LR; a->b;}");
    pin_svg("digraph{pagedir=TB; a->b;}");
    pin_svg("digraph{pagedir=XX; a->b;}");
    pin_svg("digraph{pagedir=bl; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_reads_exactly_two_characters() {
    pin_svg("digraph{pagedir=B; a->b;}");
    pin_svg("digraph{pagedir=L; a->b;}");
    pin_svg("digraph{pagedir=BLS; a->b;}");
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pagedir_warning_precedes_emit_warnings() {
    pin_svg("digraph{pagedir=LR; a->b [style=\"invis\"]; b [color=\"[0.5,red]\"];}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dpi_scales_page_and_scale_string() {
    pin_svg("digraph{dpi=96; a->b;}");
    pin_svg("digraph{resolution=96; a->b;}");
    pin_svg("digraph{dpi=300; a->b;}");
    pin_svg("digraph{dpi=\"96.5\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn resolution_is_the_dpi_fallback() {
    pin_svg("digraph{resolution=96;dpi=72; a->b;}");
}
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
fn pin_args(args: &[&str], src: &str) {
    let label = format!("{args:?} {src:?}");
    let expected = run(&oracle(), args, src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), args, src);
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_flips_plain_coordinates() {
    pin_args(&["-y", "-Tplain"], "digraph{a->b;}");
    pin_args(
        &["-y", "-Tplain"],
        "digraph{a->b [label=\"e\"]; a->c [label=\"f\"];}",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_flips_dot_geometry() {
    pin_args(
        &["-y", "-Tdot"],
        "digraph{subgraph cluster0{a->b [label=\"e\"];} c [xlabel=\"x\"];}",
    );
    pin_args(&["-y", "-Tdot"], "digraph{a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn y_flag_is_invariant_for_svg_and_canon() {
    pin_args(&["-y", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-y", "-Tcanon"], "digraph{a->b;}");
    pin_args(&["-yy", "-Tsvg"], "digraph{a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn no_value_flags_own_the_whole_token() {
    pin_args(&["-y=1", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-x=1", "-Tsvg"], "digraph{a->b;}");
    pin_args(&["-yy", "-Tsvg"], "digraph{a->b;}");
}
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
    let expected = run(
        &oracle(),
        &["-O", "-Tsvg", input.to_str().expect("utf8")],
        "",
    );
    assert!(
        expected.stdout.is_empty(),
        "reference -O should write the file, not stdout (got {} bytes)",
        expected.stdout.len()
    );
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_unterminated_group_is_a_bad_label_format() {
    pin_fmt("-Tsvg", "digraph{a[shape=record,label=\"{a|b\"]}");
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn neato_honours_tailclip_and_headclip() {
    for (args, src) in [
        (
            ["-Kneato", "-Tsvg"],
            "graph{node[shape=box];a--b[tailclip=false]}",
        ),
        (
            ["-Kneato", "-Tsvg"],
            "graph{node[shape=box];a--b[headclip=false]}",
        ),
        (
            ["-Kneato", "-Tsvg"],
            "graph{node[shape=box];a--b[tailclip=false headclip=false]}",
        ),
        (
            ["-Ksfdp", "-Tsvg"],
            "graph{node[shape=box];a--b[tailclip=false]}",
        ),
        (
            ["-Kfdp", "-Tsvg"],
            "graph{node[shape=box];a--b[headclip=false]}",
        ),
        (
            ["-Kneato", "-Tplain"],
            "graph{node[shape=box];a--b[tailclip=false]}",
        ),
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_reuses_the_edge_pos_spline() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"0,0 24,0 48,0 72,0\"]; }";
    for f in ["-Tplain", "-Tdot", "-Tsvg"] {
        pin_args(&["-Knop2", f], g);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_rejects_a_non_3n1_edge_pos() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,72,0 0,0 36,0 72,0\"]; }";
    for f in ["-Tplain", "-Tdot"] {
        pin_args(&["-Knop2", f], g);
    }
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_placed_geometry() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; a -> b; }";
    for k in ["-Knop1", "-Knop2"] {
        pin_args(&[k, "-Tdot"], g);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop2_dot_attaches_the_edge_lp() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"0,0 24,0 48,0 72,0\", label=\"x\", lp=\"36,10\"]; }";
    pin_args(&["-Knop2", "-Tdot"], g);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_node_xlp() {
    let g = "digraph G { a [pos=\"0,0!\", xlabel=\"NX\"]; b [pos=\"72,0!\"]; a -> b; }";
    pin_args(&["-Knop1", "-Tdot"], g);
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_dot_attaches_the_cluster_bb() {
    let g = "digraph G { subgraph cluster_0 { bb=\"0,0,100,50\"; \
             a [pos=\"10,10!\"]; b [pos=\"60,10!\"]; } }";
    pin_args(&["-Knop1", "-Tdot"], g);
    pin_args(&["-Knop1", "-Tplain"], g);
}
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
        "digraph G { subgraph cluster_a { label=\"A\"; bb=\"0,0,200,200\"; a [pos=\"20,20!\"]; subgraph cluster_b { label=\"B\"; bb=\"50,50,150,150\"; b [pos=\"80,80!\"]; } } }",
        "digraph G { subgraph outer { subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; } } }",
        "digraph G { subgraph cluster_0 { bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } label=\"late\"; }",
    ];
    for src in cases {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_cluster_styles_draw() {
    let cases = [
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,filled\"; fillcolor=yellow; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,filled\"; fillcolor=yellow; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=rounded; color=blue; penwidth=3; peripheries=2; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,dashed\"; color=blue; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;0.25:blue;0.25:green\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; penwidth=3; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red:blue\"; penwidth=0.3; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; colorscheme=accent3; fillcolor=\"/accent3/1:/accent3/2\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=radial; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=radial; peripheries=0; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"radial,rounded\"; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"rounded,striped\"; color=red; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=\"striped,filled\"; fillcolor=\"red;0.3:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=filled; fillcolor=red; peripheries=\"junk\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
        "digraph G { subgraph cluster_0 { label=\"A\"; style=filled; fillcolor=red; peripheries=-1; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    ];
    for src in cases {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;x:blue\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    );
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_0 { label=\"A\"; style=striped; fillcolor=\"red;0.8:blue;0.8\"; bb=\"0,0,100,50\"; a [pos=\"10,10!\"]; } }",
    );
    pin_args(
        &["-Tsvg"],
        "digraph G { subgraph cluster_a { label=\"A\"; style=rounded; a; b; a->b; } subgraph cluster_b { label=\"B\"; style=striped; fillcolor=\"red:blue\"; c; d; } }",
    );
}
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
    pin_args(
        &["-Knop1", "-Tsvg"],
        &format!("digraph{{size=\"1,1\"; viewport=\"100,100\"; {body}}}"),
    );
    pin_args(
        &["-Knop2", "-Tplain"],
        &format!("digraph{{size=\"1,1\"; viewport=\"100,100\"; {body}}}"),
    );
    for extra in [
        "rotate=90",
        "margin=\"0.5,0.5\"",
        "center=true",
        "dpi=96",
        "pad=0.2",
    ] {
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_gradient_fills_draw() {
    let cases = [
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
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,rounded\"; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,radial\"; fillcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; bgcolor=\"red:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=\"filled,striped\"; fillcolor=\"red;0.3:blue\"; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; peripheries=0; label=\"A\"; x}}",
        "digraph{subgraph cluster_a{style=filled; fillcolor=\"red:blue\"; subgraph cluster_b{style=\"filled,radial\"; fillcolor=\"green:yellow\"; y} x}}",
        "digraph{bgcolor=\"red:blue\"; a}",
        "digraph{bgcolor=\"red:blue\"; style=radial; a}",
        "digraph{bgcolor=\"red;0.6:blue\"; gradientangle=200; a}",
        "digraph{size=\"1,1\"; bgcolor=\"red:blue\"; a}",
        "digraph{rotate=90; bgcolor=\"red:blue\"; a}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\" STYLE=\"RADIAL\" GRADIENTANGLE=\"45\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE><TR><TD BGCOLOR=\"red:blue\">x</TD><TD>y</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\" STYLE=\"ROUNDED\" BORDER=\"2\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [shape=box, label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD><TABLE BGCOLOR=\"green:yellow\"><TR><TD>z</TD></TR></TABLE></TD></TR></TABLE>>]}",
        "digraph{a -> b [headlabel=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{subgraph cluster_a{label=<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>; a}}",
        "digraph{bgcolor=\"red:blue\"; a [style=filled,fillcolor=\"red:blue\"]; b [style=\"filled,radial\",fillcolor=\"red:blue\"]; subgraph cluster_c{style=filled;fillcolor=\"red:blue\"; c [style=filled,fillcolor=\"red:blue\"]} a->b->c}",
        "digraph{a [style=filled, fillcolor=\"red:blue\"]}\ndigraph{b [style=filled, fillcolor=\"red:green\"]}",
        "digraph{size=\"1,1\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{margin=\"0.5,0.5\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{viewport=\"120,80,1.5,10,20\"; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{dpi=96; a [style=filled,fillcolor=\"red:blue\"]}",
        "digraph{pad=0.2; a [style=filled,fillcolor=\"red:blue\"]}",
    ];
    for src in cases {
        pin_args(&["-Tsvg"], src);
    }
    for src in [
        "digraph{a [pos=\"0,0\", style=filled, fillcolor=\"red:blue\"]}",
        "digraph{a [pos=\"0,0\", style=\"filled,radial\", fillcolor=\"red:blue\", gradientangle=60]}",
        "digraph{a [pos=\"0,0\", shape=box, style=\"filled,rounded\", fillcolor=\"red:blue\"]}",
    ] {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop2", "-Tsvg"], src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_zero_periphery_and_arrow_fill() {
    for shape in [
        "ellipse",
        "circle",
        "box",
        "hexagon",
        "doublecircle",
        "point",
        "plaintext",
        "record",
        "cylinder",
    ] {
        for p in ["0", "1", "2", "3"] {
            for fill in ["red", "\"red:blue\""] {
                pin_args(
                    &["-Tsvg"],
                    &format!(
                        "digraph{{a [shape={shape}, peripheries={p}, style=filled, fillcolor={fill}]}}"
                    ),
                );
            }
        }
    }
    for pw in ["0", "0.5", "3"] {
        pin_args(
            &["-Tsvg"],
            &format!("digraph{{a [peripheries=0, penwidth={pw}, style=filled, fillcolor=red]}}"),
        );
    }
    for arrow in [
        "normal", "inv", "dot", "box", "diamond", "crow", "tee", "vee",
    ] {
        for extra in [
            "",
            "style=filled, ",
            "fillcolor=green, ",
            "color=blue, fillcolor=green, ",
        ] {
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
    pin_args(
        &["-Tsvg"],
        "digraph{a->a [style=filled, fillcolor=\"red:blue\"]}",
    );
    pin_args(
        &["-Tsvg"],
        "digraph{a->b [color=\"red:blue\", fillcolor=green]}",
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_root_lp_places_the_graph_label() {
    for src in [
        "digraph G { label=\"root\"; lp=\"10,20\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"0,0\"; a [pos=\"50,50!\"]; }",
        "digraph G { label=\"root\"; lp=\"100,100\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"0,-100\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"10,20\"; subgraph cluster_a { label=\"A\"; bb=\"0,0,100,100\"; a [pos=\"20,20!\"]; } }",
        "digraph G { lp=\"10,20\"; a [pos=\"10,10!\"]; }",
        "digraph G { label=\"root\"; lp=\"junk\"; a [pos=\"10,10!\"]; }",
    ] {
        pin_args(&["-Knop1", "-Tsvg"], src);
        pin_args(&["-Knop1", "-Tdot"], src);
        pin_args(&["-Knop1", "-Tplain"], src);
    }
}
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
    pin_args(
        &["-Knop1", "-Tsvg"],
        "digraph G { subgraph cluster_a { label=\"cl\"; fontname=\"NoSuchClust\"; bb=\"0,0,100,100\"; a [pos=\"10,10!\"]; b; } }",
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_clips_every_arrow_type() {
    for name in [
        "normal", "crow", "tee", "box", "diamond", "dot", "curve", "none", "inv", "vee", "pen",
        "empty", "mpty", "icurve", "invempty", "odot", "obox", "odiamond", "onormal", "otee",
        "ocrow", "ocurve", "ediamond", "ltee", "rtee", "lcrow", "rcrow", "halfopen",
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_inv_arrow_uses_the_tip_overlap() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [arrowhead=inv]; }";
    pin_args(&["-Knop1", "-Tplain"], g);
    pin_args(&["-Knop1", "-Tdot"], g);
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_crow_penwidth_zero_is_a_reference_abort() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; \
             a -> b [arrowhead=crow, penwidth=0]; }";
    let expected = run(&oracle(), &["-Knop1", "-Tplain"], g);
    assert_eq!(expected.code, None, "reference must abort on SIGABRT");
    assert!(expected.stdout.is_empty(), "reference must write no bytes");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_applies_the_overlap_adjustment() {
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
    for extra in ["sep=3", "esep=+4,2", "voro_margin=0.3"] {
        let g = format!("digraph G {{ overlap=false; {extra}; {body} }}");
        pin_args(&["-Knop1", "-Tplain"], &g);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_applies_normalize_and_scale() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]; \
                a -> b; b -> c; a -> c";
    for extra in [
        "normalize=45",
        "normalize=true",
        "normalize=-90",
        "scale=2",
        "scale=2,3",
    ] {
        let g = format!("digraph G {{ {extra}; {body} }}");
        pin_args(&["-Knop1", "-Tplain"], &g);
        pin_args(&["-Knop1", "-Tdot"], &g);
    }
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop1_overlap_warnings_follow_the_c_order() {
    let two = "digraph G { a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; a -> b }";
    for extra in [
        "overlap=prism",
        "overlap=prism0",
        "overlap=bogus",
        "overlap=scale=2",
    ] {
        pin_args(
            &["-Knop1", "-Tplain"],
            &format!("digraph G {{ {extra}; a [pos=\"0,0!\"]; b [pos=\"10,0!\"]; a -> b }}"),
        );
    }
    pin_args(
        &["-Knop1", "-Tplain"],
        "digraph G { overlap=prism; a [pos=\"0,0!\"] }",
    );
    pin_args(
        &["-Knop1", "-Tplain"],
        "digraph G { overlap=prism; a; b; a -> b }",
    );
    let _ = two;
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_ratio_drops_the_user_spline_but_keeps_the_label() {
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,64,0 10,0 30,6 40,-6 54,0\", label=\"hi\", lp=\"100,100\"] }";
    pin_args(&["-Knop2", "-Tdot"], g);
    let g = "digraph G { a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; \
             a -> b [pos=\"e,64,0 10,0 30,6 40,-6 54,0\"] }";
    for extra in [
        "-Gratio=2",
        "-Gratio=fill -Gsize=4,3",
        "-Gratio=2 -Gnotranslate=true",
    ] {
        pin_args(&["-Knop2", "-Tplain", extra], g);
        pin_args(&["-Knop2", "-Tdot", extra], g);
    }
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn graph_label_metrics_warning_precedes_node_labels() {
    let g = "digraph G { label=\"hi\"; \n             a [pos=\"0,0!\", fontname=\"NoSuchFont\"]; \n             b [pos=\"72,0!\", fontname=\"OtherFont\"]; a -> b }";
    for eng in ["-Knop1", "-Knop2"] {
        pin_args(&[eng, "-Tplain"], g);
        pin_args(&[eng, "-Tsvg"], g);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_attach_emits_record_rects() {
    let g = "digraph G { \n             a [pos=\"0,0!\", shape=record, label=\"<l>left|<r>right\"]; \n             b [pos=\"72,0!\"]; a -> b }";
    for eng in ["-Knop1", "-Knop2"] {
        pin_args(&[eng, "-Tdot"], g);
    }
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_places_node_and_edge_xlabels() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]";
    for g in [
        format!("digraph G {{ {body}; a [xlabel=\"nx\"]; a->b; b->c [xlabel=\"ex\"] }}"),
        format!("digraph G {{ {body}; a [xlabel=\"<b>hx</b>\"]; a->b [xlabel=\"<i>ey</i>\"] }}"),
        format!(
            "digraph G {{ forcelabels=false; {body}; a [xlabel=\"nx\"]; a->b [xlabel=\"ex\"] }}"
        ),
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn plain_ext_appends_the_endpoint_ports() {
    let body = "a [pos=\"0,0!\"]; b [pos=\"72,0!\"]; c [pos=\"36,40!\"]";
    for g in [
        format!("digraph G {{ {body}; a->b; b->c }}"),
        format!("digraph G {{ {body}; a->b [tailport=e, headport=w] }}"),
        format!("digraph G {{ {body}; a->b [tailport=\"n:s\", headport=\"s:n\"] }}"),
        format!("digraph G {{ {body}; a->b [tailport=\"\"]; b->c [headport=\"x\"] }}"),
        format!(
            "digraph G {{ {body}; a [shape=record, label=\"<p>1|<q>2\"]; a:p -> b [tailport=p] }}"
        ),
        format!("digraph G {{ {body}; a->b [label=\"L\"]; b->c [xlabel=\"X\"] }}"),
        format!("digraph G {{ {body}; a->a [tailport=n] }}"),
    ] {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tplain-ext"], &g);
        }
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nop_map_data_and_anchors_draw() {
    let cases = [
        "digraph{URL=\"u\"; label=<<TABLE><TR><TD>x</TD></TR></TABLE>>; a}",
        "digraph{URL=\"u\"; label=<<B>a&amp;b</B>>; a}",
        "digraph{URL=\"u\"; label=\"a&amp;b\"; a}",
        "digraph{URL=\"u\"; label=\"L\"; tooltip=\"x\\ny\"; a}",
        "digraph{URL=\"u\\G\"; target=\"t\\L\"; label=\"L\"; a}",
        "digraph{URL=\"u\"; tooltip=\"t\\G\"; label=\"L\"; a}",
        "digraph{tooltip=\"t&amp;q\"; a}",
        "digraph{URL=\"u\"; label=\"L\"; id=\"foo\"; a}",
        "digraph{id=\"foo\"; subgraph cluster_c {b} a}",
        "digraph{id=\"foo\\G\"; a->b}",
        "digraph{id=\"f\\L\"; label=\"L\"; a}",
        "digraph{id=\"foo\"; subgraph cluster_c { id=\"bar\"; b } a}",
        "digraph{URL=\"u\"; label=\"L\"; subgraph cluster_c {label=\"C\"; b} a}",
        "digraph{URL=\"u\"; subgraph cluster_c {subgraph cluster_d {label=\"D\"; b}} a}",
        "digraph{subgraph cluster_c {URL=\"v\"; label=\"C\"; b} a}",
        "digraph{subgraph cluster_c {tooltip=\"t&amp;x\\nz\"; label=\"C\"; b} a}",
        "digraph{subgraph cluster_c {label=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>; b} a}",
        "digraph{URL=\"u\"; subgraph cluster_c { href=\"\"; label=\"A\"; c } d}",
        "digraph{a[URL=\"u\"; tooltip=\"a&amp;b\"]; b}",
        "digraph{a[URL=\"u\"; tooltip=\"x\\ny\"]; b}",
        "digraph{a[URL=\"u\"; id=\"n1\"]; b}",
        "digraph{a->b[URL=\"u\"; edgetooltip=\"e&amp;t\"; headlabel=\"H\"]}",
        "digraph{a->b[URL=\"u\"; labeltooltip=\"l\\nz\"; taillabel=\"T\"]}",
        "digraph{a->b[URL=\"u\"; label=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>]}",
        "digraph{a[URL=\"u\"; xlabel=\"X\"]}",
        "digraph{a[URL=\"u\"; xlabel=<<TABLE><TR><TD HREF=\"cu\">z</TD></TR></TABLE>>]}",
        "digraph{id=\"x\\N\"; z; y}",
        "digraph{id=\"x\\E\"; a->b}",
        "digraph{id=\"x\\L\"; label=\"L\"; a}",
        "digraph{label=\"a\\Eb\"; a}",
        "digraph{URL=\"a\\Eb\"; label=\"L\"; subgraph cluster_c{label=\"C\"; b} a}",
        "digraph{class=\"g\"; a[class=\"n\"]; a->b[class=\"e\"]}",
        "digraph{class=\"g\"; subgraph cluster_c {b} a}",
        "digraph{class=\"a&amp;b\"; a}",
    ];
    for src in cases {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tsvg"], src);
        }
    }
    pin_args(
        &["-Tsvg"],
        "digraph{URL=\"u\"; id=\"foo\"; class=\"g\"; label=<<TABLE><TR><TD HREF=\"cu\">x</TD></TR></TABLE>>; a [xlabel=\"X\"]; a->b [tooltip=\"t&amp;q\"]}",
    );
    pin_args(
        &["-Kneato", "-Tsvg"],
        "digraph{URL=\"u\"; label=\"L\"; subgraph cluster_c {label=\"C\"; b} a}",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_map_attributes_decode_entities() {
    let cases = [
        "digraph{a[label=<<TABLE TOOLTIP=\"a&amp;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&#x26;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&lt;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&quot;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE HREF=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE ID=\"a&#38;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TITLE=\"a&amp;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B TITLE=\"a&#38;b\">x</B>>]}",
        "digraph{a[label=<<TABLE HREF=\"\u{e9}\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"\u{e9}\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"&#233;\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"&#xe9;\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"a&amp;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TARGET=\"a&amp;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD ID=\"a&amp;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TOOLTIP=\"a&#38;b\" HREF=\"u\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE HREF=\"a&amp;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B HREF=\"a&amp;b\">q</B>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"a&amp;amp;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"t&amp;q\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD TOOLTIP=\"t\\nq\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"t&amp;q\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TARGET=\"tg\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<B HREF=\"u\" TOOLTIP=\"t\\G\">q</B>>]}",
        "digraph{a[URL=\"v\"; label=<<B HREF=\"u\">q</B>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&#x26;#38;\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"a&#xD;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"a&#9;b\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&apos;q&apos;\">x</TD></TR></TABLE>>]}",
        "digraph{a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&amp;&lt;&gt;&quot;&apos;\">x</TD></TR></TABLE>>]}",
        "digraph{charset=\"latin1\"; a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"&#233;\">x</TD></TR></TABLE>>]}",
        "digraph{charset=\"latin1\"; a[label=<<TABLE><TR><TD HREF=\"u\" TOOLTIP=\"\u{e9}\">x</TD></TR></TABLE>>]}",
    ];
    for src in cases {
        for eng in ["-Knop1", "-Knop2"] {
            pin_args(&[eng, "-Tsvg"], src);
        }
    }
    pin_args(
        &["-Tsvg"],
        "digraph{a[label=<<TABLE HREF=\"a&amp;b\" TOOLTIP=\"&#38;q\"><TR><TD TARGET=\"t&amp;t\">x</TD></TR></TABLE>>]}",
    );
    pin_args(
        &["-Tsvg"],
        "digraph{a[label=<<TABLE TOOLTIP=\"a&bogus;b\"><TR><TD>x</TD></TR></TABLE>>]}",
    );
}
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
    for src in cases {
        pin_args(&["-Tsvg"], src);
    }
}
