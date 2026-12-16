//! The W5 oracle pins — neato.allium's GATES pin map (the 10 sets), each a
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
        "the reference dot is required for the W5 pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}
struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
}
fn run(exe: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(exe)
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
    let label = format!("-Kneato {format} {src:?}");
    let expected = run(&oracle(), &["-Kneato", format], src);
    let got = run(
        env!("CARGO_BIN_EXE_dot").as_ref(),
        &["-Kneato", format],
        src,
    );
    assert_eq!(
        got.code,
        expected.code,
        "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
fn pin_args(args: &[&str], src: &str) {
    let label = format!("-Kneato -Tcanon {args:?} {src:?}");
    let mut full: Vec<&str> = vec!["-Kneato", "-Tcanon"];
    full.extend_from_slice(args);
    let expected = run(&oracle(), &full, src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &full, src);
    assert_eq!(
        got.code,
        expected.code,
        "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
fn pin(src: &str) {
    pin_fmt("-Tcanon", src);
}
fn pin_svg(src: &str) {
    pin_fmt("-Tsvg", src);
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin1_maxiter_epsilon_canon() {
    pin("graph{ a -- b; b -- c; maxiter=0 }");
    pin("graph{ a -- b; b -- c; maxiter=1 }");
    pin("graph{ a -- b; b -- c; maxiter=banana }");
    pin("graph{ a -- b; b -- c; epsilon=0.5 }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin1_maxiter_epsilon_svg() {
    pin_svg("graph{ a -- b; b -- c; maxiter=0 }");
    pin_svg("graph{ a -- b; b -- c; maxiter=1 }");
    pin_svg("graph{ a -- b; b -- c; epsilon=0.5 }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd; maxiter=3 }");
    pin_svg("graph{ a -- b; b -- c; mode=KK; maxiter=2 }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin2_start_canon() {
    pin("graph{ a -- b; b -- c; }");
    pin("graph{ a -- b; mode=KK; start=self }");
    pin("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; start=self }");
    pin("graph{ a [pos=\"1,1!\"]; b [pos=\"2,2!\"]; a -- b; }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin2_start_svg() {
    pin_svg("graph{ a -- b; b -- c; }");
    pin_svg("graph{ a -- b; b -- c; start=12345 }");
    pin_svg("graph{ a -- b; b -- c; start=self }");
    pin_svg("graph{ a -- b; b -- c; start=regular }");
    pin_svg("graph{ a -- b; mode=KK; start=self }");
    pin_svg("graph{ a -- b; mode=KK; start=regular }");
}
#[test]
#[ignore = "oracle shape-pin"]
fn pin2_start_clock_corner_shape() {
    let expected = run(
        &oracle(),
        &["-Kneato", "-Tcanon"],
        "graph{ a -- b; start=random }",
    );
    let got = run(
        env!("CARGO_BIN_EXE_dot").as_ref(),
        &["-Kneato", "-Tcanon"],
        "graph{ a -- b; start=random }",
    );
    assert_eq!(got.code, expected.code);
    let got_s = String::from_utf8_lossy(&got.stdout);
    let exp_s = String::from_utf8_lossy(&expected.stdout);
    let seed_of = |s: &str| -> Option<String> {
        s.split("start=").nth(1).map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
    };
    let got_seed = seed_of(&got_s).unwrap_or_default();
    assert!(
        !got_seed.is_empty() && got_seed.bytes().all(|b| b.is_ascii_digit()),
        "port: {got_s}"
    );
    let digits = seed_of(&exp_s).unwrap_or_default();
    assert!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "reference writeback is not a decimal: {digits}"
    );
    let norm = |s: &str| {
        s.split(|c: char| c.is_ascii_digit())
            .collect::<Vec<_>>()
            .join("N")
    };
    assert_eq!(norm(&got_s), norm(&exp_s), "the writeback's shape diverges");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin3_model_canon() {
    pin("graph{ a -- b; b -- c; model=mds }");
    pin("graph{ a -- b; model=banana }");
    pin("graph{ a -- b; c -- d; model=circuit }");
    pin("graph{ a -- b; b -- c; mode=sgd; model=circuit }");
    pin("graph{ a -- b; b -- c; mode=sgd; model=mds }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin3_model_svg() {
    pin_svg("graph{ a -- b; b -- c; model=mds; edge [len=2] }");
    pin_svg("graph{ a -- b; b -- c; model=subset }");
    pin_svg("graph{ a -- b; b -- c; model=circuit }");
    pin_svg("graph{ a -- b; c -- d; model=circuit }");
    pin_svg("graph{ a -- b; b -- c; model=shortpath }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin4_mode_canon() {
    pin("graph{ a -- b; c -- d; mode=KK }");
    pin("graph{ a -- b; c -- d; }");
    pin("graph{ a -- b; b -- c; mode=sgd }");
    pin("graph{ a -- b; mode=bogus }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin4_mode_svg() {
    pin_svg("graph{ a -- b; c -- d; mode=KK }");
    pin_svg("graph{ a -- b; c -- d; }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd; model=subset }");
    pin_svg("graph{ a -- b; b -- c; mode=major }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin5_stresswt_canon() {
    pin("graph{ a -- b; b -- c; stresswt=banana }");
    pin("graph{ a -- b; b -- c; stresswt=-3 }");
    pin("graph{ a -- b; b -- c; stresswt=0 }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin5_stresswt_svg() {
    pin_svg("graph{ a -- b; b -- c; stresswt=1 }");
    pin_svg("graph{ a -- b; b -- c; stresswt=2 }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin6_reduce_deletions() {
    pin_args(&["-x"], "graph{ a; b -- c; d -- e; d -- f; }");
    pin_args(&[], "graph{ a; b -- c; d -- e; d -- f; }");
    pin_args(&["-x"], "graph{ a -- b; b -- c; c -- d; }");
    pin_args(&["-x"], "graph{ a -- b; b -- c; c -- d; a -- a }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin7_dim_canon() {
    pin("graph{ a [pos=\"1,1\", z=5]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin("graph{ a -- b; dimen=1 }");
    pin("graph{ a [pos=\"1,1\", z=7]; b [pos=\"2,2\", z=1]; a -- b; dim=3 }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin7_dim_svg() {
    pin_svg("graph{ a [pos=\"1,1\", z=5]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dim=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dimen=3; dim=2 }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin8_pack_canon() {
    pin("graph{ a -- b; c -- d; }");
    pin("graph{ a -- b; c -- d; subgraph cluster_x { a; c } }");
    pin("graph{ a -- b; c -- d; packmode=node }");
    pin("graph{ a -- b; c -- d; pack=t }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin8_pack_svg() {
    pin_svg("graph{ a -- b; c -- d; }");
    pin_svg("graph{ a -- b; c -- d; packmode=node }");
    pin_svg("graph{ a -- b; c -- d; pack=true }");
    pin_svg("graph{ a -- b; c -- d; pack=4 }");
    pin_svg("graph{ a -- b; c -- d; pack=t }");
    pin_svg("graph{ a -- b; c -- d; a [pos=\"1,1!\"] }");
    pin_svg("graph{ a -- b; c -- d; a [pos=\"1,1\", pin=true] }");
    pin_svg("graph{ a -- b; c -- d; subgraph cluster_x { a; c } }");
    pin_svg("graph{ a -- b; c -- d; e -- f }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin9_boundaries_canon() {
    {
        let src = "graph{ a -- b; b -- c; mode=hier }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs mode=hier");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs mode=hier");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "mode=hier canon bytes"
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&expected.stderr),
            "mode=hier stderr"
        );
    }
    {
        let src = "graph{ a -- b; b -- c; mode=ipsep }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs mode=ipsep");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs mode=ipsep");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "mode=ipsep canon bytes"
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&expected.stderr),
            "mode=ipsep stderr"
        );
    }
    {
        let src = "graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ortho }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs cAdjust");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs cAdjust");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "overlap=ortho"
        );
    }
    {
        let src = "graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=vpsc }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs vpscAdjust");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs vpscAdjust");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "overlap=vpsc"
        );
    }
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ipsep }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin9_boundaries_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ipsep }");
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin10_adjust_canon() {
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; normalize=0 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=false }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=true }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=scale }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=oscale; sep=\"4\" }");
    pin("graph{ a -- b; b -- c; notranslate=true }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin10_adjust_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; scale=2 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; sep=\"0.2\" }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=true }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=false }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=oscale; sep=\"4\" }");
    pin_svg("graph{ a -- b; b -- c; notranslate=true }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin11_pinned_split_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=-95.5 }");
    pin_svg("graph{ a [pos=\"0,0\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0\", pin=true]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; d; a -- b; c -- d }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; a -- b; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0\", pin=true]; b [pos=\"3,1\"]; a -- b; normalize=17 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; d; a -- b; c -- d }");
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin12_poly_kind_svg() {
    pin_svg(
        "graph{ a [pos=\"0,0!\"]; b [pos=\"0.05,0.05!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }",
    );
    pin_svg(
        "graph{ a [pos=\"0,0!\", shape=circle]; b [pos=\"0.05,0.05!\", shape=circle]; c [pos=\"0.5794,0.4793!\", shape=circle]; overlap=voro }",
    );
    pin_svg(
        "graph{ a [pos=\"0,0!\", regular=true]; b [pos=\"0.05,0.05!\", regular=true]; c [pos=\"0.5794,0.4793!\", regular=true]; overlap=voro }",
    );
    pin_svg(
        "graph{ a [pos=\"0,0!\", shape=box]; b [pos=\"0.05,0.05!\", shape=box]; c [pos=\"0.5794,0.4793!\", shape=box]; overlap=voro }",
    );
    pin_svg("graph{ a [pos=\"0,0!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }");
    pin(
        "graph{ a [pos=\"0,0!\"]; b [pos=\"0.05,0.05!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }",
    );
    pin(
        "graph{ a [pos=\"0,0!\", shape=circle]; b [pos=\"0.05,0.05!\", shape=circle]; c [pos=\"0.5794,0.4793!\", shape=circle]; overlap=voro }",
    );
}
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn sgd_all_fixed_matches_the_oracle() {
    pin(
        "graph{ mode=sgd; a [pos=\"0,0!\"]; b [pos=\"1,1!\"]; c [pos=\"2,0.5!\"]; a -- b; b -- c; }",
    );
    pin_svg(
        "graph{ mode=sgd; a [pos=\"0,0!\"]; b [pos=\"1,1!\"]; c [pos=\"2,0.5!\"]; a -- b; b -- c; }",
    );
}
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin11_process_stream_carries_across_graphs() {
    let src = "graph{ a -- b; start=7 }\ngraph{ c -- d; start=7 }\n";
    let expected = run(&oracle(), &["-Kneato", "-Tsvg"], src);
    let got = run(
        env!("CARGO_BIN_EXE_dot").as_ref(),
        &["-Kneato", "-Tsvg"],
        src,
    );
    assert_eq!(got.code, expected.code);
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "the second graph's bytes prove the stream carry"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn chk_port_warnings_match_the_reference() {
    let cases = [
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b:bar}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo:n->b}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b; a:bar->b; a->b:baz}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:s->b:n}",
        "digraph{node[shape=record]; a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:f0->b}",
        "digraph{node[shape=record]; a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:zz->b:yy}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b [headport=\"bar\"]}",
        "graph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo--b}",
    ];
    for src in cases {
        for eng in [&["-Kneato"][..], &["-Kfdp"], &["-Knop1"], &["-Knop2"], &[]] {
            let mut args: Vec<&str> = eng.to_vec();
            args.push("-Tsvg");
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            let label = format!("{args:?} {src:?}");
            assert_eq!(
                got.code,
                expected.code,
                "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn reduce_x_deletes_nodes_match_the_reference() {
    let cases = [
        "digraph G { a->b; c; }",
        "digraph G { a->b; c [label=\"C label\", xlabel=\"xx\"]; }",
        "digraph G { subgraph cluster_x { x1->x2 } y; }",
        "digraph G { a->b; c [shape=box, label=\"dead node\"]; }",
        "digraph G { a->b->c->a; d; }",
        "digraph G { a->b->c->a; d->e; }",
        "digraph G { subgraph cluster_x { x1->x2->x3->x1 } y; }",
        "digraph G { rankdir=LR; a->b; c; }",
        "digraph G { a->b [label=\"e1\"]; c->d; e; }",
        "digraph G { node [shape=record]; a->b; c [label=\"<f0> x|<f1> y\"]; }",
        "digraph G { a->b; c [pin=true]; }",
        "digraph G { a->b; c [pos=\"100,200\"]; }",
        "digraph G { a->b; c [pos=\"junk\"]; }",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let args = ["-Kneato", "-x", fmt];
            let label = format!("{args:?} {src:?}");
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            assert_eq!(
                got.code,
                expected.code,
                "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
    }
}
