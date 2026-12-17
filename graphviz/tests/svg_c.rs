//! The SVG renderer (`-Tsvg`) — Task 14's byte-exact gate against the
#![allow(
    clippy::possible_missing_else,
    reason = "compacted layout joins block ends and follow-up statements on one line"
)]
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
fn error_lines(stderr: &str) -> String {
    let mut out = String::new();
    for line in stderr.split_inclusive('\n') {
        if line.starts_with("Warning: ") {
            continue;
        }
        out.push_str(line);
    }
    out
}
fn assert_warnings_are_ours_subset(
    ours_err: &str,
    theirs_err: &str,
    context: &str,
    spelling: &str,
) {
    let ours: Vec<&str> = ours_err
        .lines()
        .filter(|l| l.starts_with("Warning: "))
        .collect();
    if ours.is_empty() {
        return;
    }
    let mut theirs = theirs_err.lines().filter(|l| l.starts_with("Warning: "));
    for want in &ours {
        assert!(
            theirs.any(|have| have == *want),
            "{spelling} {context}: our warning {want:?} is absent from C's stderr in order"
        );
    }
}
fn oracle() -> Option<PathBuf> {
    let path = under_cross_validate(&["ref-root", "bin", "dot"]);
    if path.is_none() {
        eprintln!("skipping oracle check: cross-validate/ref-root/bin/dot not found");
    }
    path
}
fn run_dot(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}
fn run_ref(dot: &Path, args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(dot), args, stdin)
}
fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = cmd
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
        .write_all(stdin)
        .or_else(|e| {
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                Ok(())
            } else {
                Err(e)
            }
        })
        .expect("write stdin");
    child.wait_with_output().expect("wait for dot")
}
fn code(out: &std::process::Output) -> i32 {
    out.status.code().expect("exit code")
}
fn collect_texts(prims: &[graphviz::rich::Prim]) -> Vec<&str> {
    let mut out = Vec::new();
    for p in prims {
        match p {
            graphviz::rich::Prim::Text { text, .. } => out.push(text.as_str()),
            graphviz::rich::Prim::Group { children, .. } => out.extend(collect_texts(children)),
            _ => {}
        }
    }
    out
}
fn svg_goldens() -> Option<Vec<(PathBuf, &'static str, Vec<u8>)>> {
    let dir = under_cross_validate(&["golden", "svg"])?;
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut corpus: Vec<PathBuf> = Vec::new();
    let corpus_roots: Vec<PathBuf> = [
        manifest.join("../../../..").join("cross-validate"),
        manifest.join("..").join("cross-validate"),
    ]
    .into_iter()
    .filter(|p| p.exists())
    .collect();
    if let Some(list) = corpus_roots
        .iter()
        .map(|r| r.join("corpus.list"))
        .find(|p| p.exists())
    {
        if let Ok(body) = std::fs::read_to_string(list) {
            corpus.extend(body.lines().filter(|l| !l.trim().is_empty()).map(|rel| {
                corpus_roots
                    .iter()
                    .map(|r| r.join(rel))
                    .find(|p| p.exists())
                    .unwrap_or_else(|| corpus_roots[0].join(rel))
            }));
        }
    }
    for root in corpus_roots.iter().rev() {
        let mut stack = vec![root.join("corpus")];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(entry.path());
                } else {
                    corpus.push(entry.path());
                }
            }
        }
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_str()?.to_string();
        let (spelling, base) = if let Some(b) = name.strip_suffix(".nop2.svg") {
            ("-Knop2", b)
        } else if let Some(b) = name.strip_suffix(".svg") {
            ("-Knop1", b)
        } else {
            continue;
        };
        let Some(corpus_file) = corpus
            .iter()
            .find(|f| f.file_name().is_some_and(|n| n.to_str() == Some(base)))
        else {
            eprintln!(
                "SKIP svg golden {name}: no corpus file named {base} on this branch \
                 (a parallel wave's shared-dir leftover)"
            );
            continue;
        };
        let corpus_file = corpus_file.clone();
        let bytes = std::fs::read(entry.path()).ok()?;
        out.push((corpus_file, spelling, bytes));
    }
    Some(out)
}
fn first_diff_line(expected: &[u8], actual: &[u8]) -> String {
    let eb = String::from_utf8_lossy(expected).into_owned();
    let ab = String::from_utf8_lossy(actual).into_owned();
    let e: Vec<&str> = eb.lines().collect();
    let a: Vec<&str> = ab.lines().collect();
    let mut i = 0;
    while i < e.len() && i < a.len() && e[i] == a[i] {
        i += 1;
    }
    let lo = i.saturating_sub(2);
    let hi = i + 3;
    let mut out = String::from("first difference:\n");
    for n in lo..hi.max(i + 1) {
        if n < e.len() {
            out.push_str(&format!("  expected {:4}: {}\n", n + 1, e[n]));
        }
        if n < a.len() {
            out.push_str(&format!("  actual   {:4}: {}\n", n + 1, a[n]));
        }
        if n >= e.len() && n >= a.len() {
            break;
        }
    }
    out
}
#[test]
fn svg_corpus_matches_reference_byte_for_byte() {
    let Some(goldens) = svg_goldens() else {
        eprintln!("skipping: cross-validate/golden/svg not found");
        return;
    };
    assert!(
        !goldens.is_empty(),
        "cross-validate/golden/svg resolved to no goldens"
    );
    let Some(dot) = oracle() else { return };
    let mut failures = Vec::new();
    for (corpus, spelling, expected) in &goldens {
        let input = std::fs::read(corpus).expect("corpus file readable");
        let ours = run_dot(&[spelling, "-Tsvg"], &input);
        assert_eq!(code(&ours), 0, "{spelling} -Tsvg {}", corpus.display());
        if ours.stdout != *expected {
            failures.push(format!(
                "{} {}: {}",
                spelling,
                corpus.display(),
                first_diff_line(expected, &ours.stdout)
            ));
            continue;
        }
        let theirs = run_ref(&dot, &[spelling, "-Tsvg"], &input);
        assert_eq!(
            theirs.stdout,
            *expected,
            "oracle drift on {}",
            corpus.display()
        );
    }
    assert!(
        failures.is_empty(),
        "{} of {} svg goldens differ:\n{}",
        failures.len(),
        goldens.len(),
        failures.join("\n")
    );
}
#[test]
fn svg_nop_corpus_matches_reference() {
    let Some(dot) = oracle() else { return };
    let Some(list) = under_cross_validate(&["corpus.list"]) else {
        eprintln!("skipping: cross-validate/corpus.list not found");
        return;
    };
    let files: Vec<PathBuf> = std::fs::read_to_string(list)
        .expect("corpus.list readable")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|rel| under_cross_validate(&[rel]))
        .collect();
    assert!(!files.is_empty(), "corpus.list resolved to no files");
    let mut checked = 0;
    let mut failures = Vec::new();
    let mut boundary = 0;
    for spelling in ["-Knop1", "-Knop2"] {
        for corpus in &files {
            let input = std::fs::read(corpus).expect("corpus readable");
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], &input);
            let ours = run_dot(&[spelling, "-Tsvg"], &input);
            if code(&theirs) == 0 {
                if ours.stdout != theirs.stdout {
                    failures.push(format!("{spelling} {}", corpus.display()));
                }
                checked += 1;
                continue;
            }
            assert_eq!(code(&ours), 1, "{} {}", spelling, corpus.display());
            let ours_err = String::from_utf8_lossy(&ours.stderr);
            let theirs_raw = String::from_utf8_lossy(&theirs.stderr);
            let ours_filtered = error_lines(&ours_err);
            let theirs_err = error_lines(&theirs_raw);
            assert_warnings_are_ours_subset(
                &ours_err,
                &theirs_raw,
                &corpus.display().to_string(),
                spelling,
            );
            let first_ref = theirs_err.lines().next().unwrap_or("");
            assert!(
                ours_filtered.starts_with(first_ref),
                "{spelling} {}: layout failure text differs",
                corpus.display()
            );
            if ours_err.contains("is not implemented in this build") {
                boundary += 1;
                assert!(ours.stdout.is_empty(), "boundary failures write nothing");
                continue;
            }
            assert_eq!(
                ours_filtered,
                theirs_err,
                "{} {}",
                spelling,
                corpus.display()
            );
            assert_eq!(
                ours.stdout,
                theirs.stdout,
                "{spelling} {}: degenerate page diverges{}",
                corpus.display(),
                first_diff_line(&theirs.stdout, &ours.stdout)
            );
            checked += 1;
        }
    }
    eprintln!(
        "svg corpus scan: {checked} comparisons (all byte-exact), {boundary} P24 boundary stops"
    );
    assert!(
        failures.is_empty(),
        "{} of {} comparisons differ:\n{}",
        failures.len(),
        checked,
        failures.join("\n")
    );
}
#[test]
fn nop_failure_still_renders_the_degenerate_page() {
    let Some(dot) = oracle() else { return };
    let input = b"digraph{a [label=\"x\"] b [label=\"y\"] a -> b}";
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
    assert_eq!(code(&theirs), 1);
    let ours = run_dot(&["-Knop1", "-Tsvg"], input);
    assert_eq!(code(&ours), 1);
    assert_eq!(ours.stdout, theirs.stdout);
    assert_eq!(ours.stderr, theirs.stderr);
}
#[test]
fn rich_result_layer_is_the_render_input() {
    let source = "digraph{a [pos=\"0,0\"] b [pos=\"120,60\"] a -> b}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    assert_eq!(rich.page.width, 182);
    assert_eq!(rich.page.height, 104);
    assert_eq!(rich.page.page_bb, ((0, 0), (182, 104)));
    assert_eq!(rich.page.translation, (4.0, -100.0));
    assert_eq!(rich.page.clip, ((-4.0, -4.0), (178.0, 100.0)));
    let mut prims = rich.prims.iter();
    matches!(
        prims.next().expect("background"),
        graphviz::rich::Prim::Polygon { .. }
    );
    matches!(
        prims.next().expect("node comment"),
        graphviz::rich::Prim::Comment(_)
    );
}
#[test]
fn minimal_svg_document_is_pinned() {
    let source = "digraph{a [pos=\"0,0\"] b [pos=\"120,60\"] a -> b}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes, false).unwrap();
    let expected: &[u8] = include_bytes!("svg_c/minimal_nop1.svg");
    if bytes.as_slice() != expected {
        panic!(
            "minimal svg document drifted:\n{}",
            first_diff_line(expected, &bytes)
        );
    }
}
#[test]
fn emit_walk_follows_the_edge_seq_dict() {
    let source = "digraph{a [pos=\"0,0\"]; b [pos=\"120,0\"]; c [pos=\"0,120\"]; d [pos=\"120,120\"]; a -> c; a -> b}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let names: Vec<&str> = rich
        .prims
        .iter()
        .filter_map(|p| match p {
            graphviz::rich::Prim::Comment(n) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        ["a", "b", "a->b", "c", "a->c", "d"],
        "out-edges must draw heads in AGSEQ order"
    );
    if let Some(dot) = oracle() {
        let input = source.as_bytes();
        let ours = run_dot(&["-Knop1", "-Tsvg"], input);
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
        assert_eq!(ours.stdout, theirs.stdout);
    }
}
#[test]
fn empty_label_spans_are_not_emitted() {
    let source = "digraph{n [shape=record, pos=\"0,0\", label=\"\\n\\nDecl\"]}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let texts: Vec<&str> = collect_texts(&rich.prims);
    assert_eq!(texts, ["Decl"], "empty spans must not render");
    let source = "digraph{n [pos=\"0,0\", label=\"\\n\\nx\"]}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    assert_eq!(collect_texts(&rich.prims), ["x"]);
}
#[test]
fn record_orientation_follows_the_real_rankdir() {
    let dim = |source: &str| -> (f64, f64) {
        let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
        graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
        let rich =
            graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
        fn first_node_polygon(prims: &[graphviz::rich::Prim]) -> Option<(f64, f64)> {
            for prim in prims {
                match prim {
                    graphviz::rich::Prim::Group { children, .. } => {
                        if let Some(d) = first_node_polygon(children) {
                            return Some(d);
                        }
                    }
                    graphviz::rich::Prim::Polygon { pts, .. } => {
                        let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
                        let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
                        return Some((
                            xs.iter().cloned().fold(f64::MIN, f64::max)
                                - xs.iter().cloned().fold(f64::MAX, f64::min),
                            ys.iter().cloned().fold(f64::MIN, f64::max)
                                - ys.iter().cloned().fold(f64::MAX, f64::min),
                        ));
                    }
                    _ => {}
                }
            }
            None
        }
        first_node_polygon(&rich.prims).expect("no outline polygon")
    };
    let (w, h) = dim("digraph{n [shape=record, pos=\"0,0\", label=\"aaa|bbb|ccc\"]}");
    assert!(
        w > h,
        "default rankdir stacks `|` fields horizontally ({w}x{h})"
    );
    let (w, h) = dim("digraph{rankdir=LR; n [shape=record, pos=\"0,0\", label=\"aaa|bbb|ccc\"]}");
    assert!(h > w, "rankdir=LR stacks `|` fields vertically ({w}x{h})");
}
#[test]
fn landscape_orientation_matches_the_reference() {
    let source = "digraph{orientation=landscape; a [pos=\"0,0\"] b [pos=\"120,60\"] a -> b}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "landscape renders since T7a");
    assert!(
        String::from_utf8_lossy(&ours.stdout).contains("rotate(-90) translate(-178 100)"),
        "the rotated transform: {:?}",
        String::from_utf8_lossy(&ours.stdout)
    );
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "landscape bytes"
        );
    }
}
#[test]
fn xlabel_placement_interleaved_tails_match_reference() {
    let Some(dot) = oracle() else { return };
    let Some(probe) = under_cross_validate(&["corpus", "custom", "custom-pos-edges.gv"]) else {
        eprintln!("skipping: probe corpus missing");
        return;
    };
    let input = std::fs::read_to_string(probe).expect("probe readable");
    let ours = run_dot(&["-Knop1", "-Tsvg"], input.as_bytes());
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input.as_bytes());
    assert_eq!(ours.stdout, theirs.stdout);
}
#[test]
fn aabbaabb_disjoint_in_both_axes_scores_zero() {
    let here = [0.0, 0.0, 10.0, 10.0];
    let far = [1000.0, 1000.0, 1010.0, 1010.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, far), 0.0);
    let aside = [20.0, 0.0, 30.0, 10.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, aside), 0.0);
    let touching = [10.0, 10.0, 20.0, 20.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, touching), 0.0);
    let overlapping = [5.0, 5.0, 15.0, 15.0];
    assert_eq!(
        graphviz::common::xlabel::aabbaabb_area(here, overlapping),
        25.0
    );
}
#[test]
fn consecutive_spaces_escape_as_nbsp_in_comments_and_titles() {
    let source = "digraph{\"x  y\" [pos=\"0,0\", label=\"two  spaces\"]}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes, false).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("<!-- x &#160;y -->"), "comment: {text}");
    assert!(text.contains("<title>x &#160;y</title>"), "title: {text}");
    assert!(text.contains("two &#160;spaces"), "label: {text}");
}
#[test]
fn unknown_shape_warns_and_renders_the_box_fallback() {
    let Some(dot) = oracle() else { return };
    let input = b"digraph{a [pos=\"0,0\", shape=frobnicate]}";
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
    let ours = run_dot(&["-Knop1", "-Tsvg"], input);
    assert_eq!(code(&ours), 0);
    assert_eq!(ours.stderr, theirs.stderr, "same warning text");
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        "Warning: using box for unknown shape frobnicate\n"
    );
    assert_eq!(ours.stdout, theirs.stdout, "same box fallback bytes");
}
#[test]
fn nop_failure_with_labeled_edge_emits_the_empty_edge_group() {
    let Some(dot) = oracle() else { return };
    let input = b"digraph{a [label=\"x\"]; b [label=\"y\"]; a -> b [label=\"E\"];}";
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
    let ours = run_dot(&["-Knop1", "-Tsvg"], input);
    assert_eq!(code(&theirs), 1);
    assert_eq!(code(&ours), 1);
    assert_eq!(ours.stderr, theirs.stderr);
    assert_eq!(ours.stdout, theirs.stdout);
    assert!(
        ours.stdout.is_empty(),
        "16.1.3 skips rendering when layout fails"
    );
}
#[test]
fn epsf_shapes_size_and_draw() {
    let Some(dot) = oracle() else { return };
    let dir = std::env::temp_dir().join(format!(
        "graphviz-epsf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let eps = dir.join("shape.eps");
    std::fs::write(
        &eps,
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 10 20 110 220\n% end\n",
    )
    .expect("write eps");
    let src = format!(
        "digraph{{a[shape=epsf,shapefile=\"{}\",label=\"hi\"]; b; a->b}}",
        eps.display()
    );
    for fmt in ["-Tsvg", "-Tdot", "-Tplain", "-Tcanon"] {
        let theirs = run_ref(&dot, &[fmt], src.as_bytes());
        let ours = run_dot(&[fmt], src.as_bytes());
        assert_eq!(code(&ours), code(&theirs), "{fmt} exit");
        assert_eq!(ours.stderr, theirs.stderr, "{fmt} stderr");
        assert_eq!(ours.stdout, theirs.stdout, "{fmt} stdout");
    }
    let theirs = run_ref(&dot, &["-Tplain"], b"digraph{a[shape=epsf]}");
    let ours = run_dot(&["-Tplain"], b"digraph{a[shape=epsf]}");
    assert_eq!(ours.stdout, theirs.stdout);
    assert_eq!(ours.stderr, theirs.stderr);
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        "Warning: shapefile not set or not found for epsf node a\n"
    );
}
#[test]
fn star_and_cylinder_render() {
    let Some(dot) = oracle() else { return };
    for (src, argv) in [
        ("digraph{a [shape=star label=\"x\"]}", vec!["-Tsvg"]),
        ("digraph{a [shape=cylinder label=\"x\"]}", vec!["-Tsvg"]),
        ("digraph{a [shape=star]}", vec!["-Tsvg"]),
        (
            "digraph{a [shape=cylinder style=filled fillcolor=yellow]}",
            vec!["-Tsvg"],
        ),
        (
            "digraph{a [shape=cylinder] b->a [tailport=s]}",
            vec!["-Tsvg"],
        ),
        (
            "digraph{a [pos=\"0,0!\", shape=star label=\"x\"]}",
            vec!["-Knop1", "-Tsvg"],
        ),
        (
            "digraph{a [pos=\"0,0!\", shape=cylinder label=\"x\"]}",
            vec!["-Knop1", "-Tsvg"],
        ),
    ] {
        let ours = run_dot(&argv, src.as_bytes());
        assert_eq!(code(&ours), 0, "{src} {argv:?}");
        let theirs = run_ref(&dot, &argv, src.as_bytes());
        assert_eq!(code(&theirs), 0, "{src} {argv:?}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{src} {argv:?}"
        );
    }
}
#[test]
fn rounded_style_matches_the_reference() {
    let Some(dot) = oracle() else { return };
    for src in [
        &b"digraph{a [pos=\"0,0\", style=rounded, label=\"RR\"]}"[..],
        b"digraph{a [pos=\"0,0\", shape=Mrecord, label=\"{a|b}\"]}",
        b"digraph{a [pos=\"0,0\", shape=Mcircle, label=\"C\"]}",
        b"digraph{a [pos=\"0,0\", style=\"rounded,filled\", fillcolor=gold]}",
    ] {
        let ours = run_dot(&["-Knop1", "-Tsvg"], src);
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], src);
        assert_eq!(code(&ours), 0);
        assert_eq!(
            ours.stdout,
            theirs.stdout,
            "rounded style diverges for {}",
            String::from_utf8_lossy(src)
        );
    }
}
#[test]
fn option_shape_polygons_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let shapes = [
        "promoter",
        "cds",
        "terminator",
        "utr",
        "insulator",
        "ribosite",
        "rnastab",
        "proteasesite",
        "proteinstab",
        "primersite",
        "restrictionsite",
        "fivepoverhang",
        "threepoverhang",
        "noverhang",
        "assembly",
        "signature",
        "rpromoter",
        "larrow",
        "rarrow",
        "lpromoter",
        "Mdiamond",
        "Msquare",
        "Mcircle",
        "note",
        "tab",
        "folder",
        "box3d",
        "component",
        "underline",
    ];
    let styles = [
        "",
        "style=filled",
        "style=rounded",
        "style=\"rounded,filled\"",
    ];
    let mut checked = 0;
    for shape in shapes {
        for style in styles {
            let src = format!(
                "digraph{{a [shape={shape} {style} label=\"Lb\"] b [shape=box]; a -> b }}\n"
            );
            let ours = run_dot(&["-Tsvg"], src.as_bytes());
            let theirs = run_ref(&dot, &["-Tsvg"], src.as_bytes());
            assert_eq!(code(&ours), 0, "{shape} [{style}]");
            assert_eq!(
                ours.stdout,
                theirs.stdout,
                "{shape} [{style}]: {}",
                first_diff_line(&theirs.stdout, &ours.stdout)
            );
            checked += 1;
        }
    }
    eprintln!("option-shape pin: {checked} shape x style pages byte-exact");
}
#[test]
fn html_head_and_tail_labels_match_the_reference() {
    let Some(dot) = oracle() else { return };
    for src in [
        "digraph{ a->b [headlabel=<<B>h</B>> taillabel=<<I>t</I>> label=\"x\"] }",
        "digraph{ a->b [headlabel=<<TABLE><TR><TD>h</TD></TR></TABLE>>] }",
    ] {
        for mode in ["-Tsvg", "-Tdot"] {
            let ours = run_dot(&[mode], src.as_bytes());
            let theirs = run_ref(&dot, &[mode], src.as_bytes());
            assert_eq!(code(&ours), 0, "{mode} {src}");
            assert_eq!(
                ours.stdout,
                theirs.stdout,
                "{mode} {src}: {}",
                first_diff_line(&theirs.stdout, &ours.stdout)
            );
        }
    }
}
#[test]
fn colorscheme_is_per_object() {
    let Some(dot) = oracle() else { return };
    for src in [
        "digraph{ node [style=filled color=1]; a [colorscheme=rdbu5]; b }",
        "digraph{ colorscheme=rdbu5; node [style=filled color=1]; a }",
        "digraph{ subgraph cluster_0 { colorscheme=rdbu5; color=3; fontcolor=3; label=\"c\"; a } }",
        "digraph{ node [colorscheme=rdbu5 color=1 style=filled fontcolor=3]; a [label=\"x\"] }",
    ] {
        let ours = run_dot(&["-Tsvg"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Tsvg"], src.as_bytes());
        assert_eq!(code(&ours), 0, "{src}");
        assert_eq!(
            ours.stdout,
            theirs.stdout,
            "{src}: {}",
            first_diff_line(&theirs.stdout, &ours.stdout)
        );
    }
}
#[test]
fn decorated_html_tables_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let labels = [
        "<<TABLE><TR><TD>x</TD><TD>y</TD></TR></TABLE>>",
        "<<TABLE BORDER=\"3\"><TR><TD>x</TD></TR></TABLE>>",
        "<<TABLE BORDER=\"3\" STYLE=\"ROUNDED\"><TR><TD>x</TD></TR></TABLE>>",
        "<<TABLE CELLBORDER=\"4\"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>",
        "<<TABLE CELLBORDER=\"0\" BORDER=\"6\"><TR><TD BGCOLOR=\"red\">x</TD></TR></TABLE>>",
        "<<TABLE BGCOLOR=\"grey\" BORDER=\"4\"><TR><TD>x</TD></TR></TABLE>>",
        "<<TABLE COLOR=\"red\"><TR><TD>x</TD></TR></TABLE>>",
        "<<TABLE><TR><TD COLOR=\"red\">x</TD><TD>y</TD></TR></TABLE>>",
        "<<TABLE><TR><TD><TABLE BGCOLOR=\"pink\"><TR><TD>in</TD></TR></TABLE></TD></TR></TABLE>>",
        "<<TABLE ROWS=\"*\"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>",
        "<<TABLE COLUMNS=\"*\"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>",
        "<<TABLE><TR><TD>x</TD><VR/><TD>y</TD></TR></TABLE>>",
        "<<TABLE><TR><TD>x</TD></TR><HR/><TR><TD>y</TD></TR></TABLE>>",
        "<<TABLE><TR><TD ROWSPAN=\"2\">x</TD><TD>y</TD></TR><TR><TD>z</TD></TR><HR/><TR><TD>w</TD></TR><TR><TD>v</TD></TR></TABLE>>",
        "<<TABLE SIDES=\"LBR\"><TR><TD>x</TD></TR></TABLE>>",
        "<<TABLE><TR><TD>x</TD></TR><TR><TD ROWSPAN=\"2\">y</TD></TR></TABLE>>",
        "<<TABLE STYLE=\"INVIS\"><TR><TD>x</TD></TR></TABLE>>",
    ];
    let mut checked = 0;
    for label in labels {
        let src = format!("digraph{{a [shape=plaintext label={label}]}}\n");
        let ours = run_dot(&["-Tsvg"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Tsvg"], src.as_bytes());
        assert_eq!(code(&ours), 0, "{label}");
        assert_eq!(
            ours.stdout,
            theirs.stdout,
            "{label}: {}",
            first_diff_line(&theirs.stdout, &ours.stdout)
        );
        checked += 1;
    }
    eprintln!("html-draw pin: {checked} table pages byte-exact");
}
#[test]
fn edge_html_gradient_draws() {
    let table = "<<TABLE BGCOLOR=\"red:blue\"><TR><TD>x</TD></TR></TABLE>>";
    let legs = [
        format!("digraph{{a [pos=\"0,0\"]; b [pos=\"0,0\"]; a -> b [label={table}]}}"),
        format!("digraph{{a -> b [headlabel={table}]}}"),
        format!("digraph{{a -> b [taillabel={table}]}}"),
    ];
    let engines = ["-Knop1", "-Kdot", "-Kdot"];
    for (src, engine) in legs.iter().zip(engines) {
        let ours = run_dot(&[engine, "-Tsvg"], src.as_bytes());
        assert_eq!(code(&ours), 0, "{engine} {src}");
        let text = String::from_utf8_lossy(&ours.stdout);
        assert!(
            text.contains("<linearGradient id=\"l_0\"") && text.contains("fill=\"url(#l_0)\""),
            "{engine} {src} draws the gradient"
        );
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &[engine, "-Tsvg"], src.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{engine} {src}"
            );
        }
    }
}
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "non-Latin-1 projection")]
fn model_strings_project_to_latin1_bytes() {
    let _ = graphviz::common::shape::text::project_latin1("\u{2022}");
}
#[test]
fn utf8_label_survives_the_round_trip() {
    let source = "digraph{u1 [pos=\"0,0\", label=\"中文\"]}";
    let projected: String = source.bytes().map(|b| b as char).collect();
    let mut graph = graphviz::cgraph::parser::parse_dot(&projected).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes, false).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let line = text.lines().find(|l| l.contains("font-size")).unwrap();
    assert!(line.contains("中文"), "{line}");
    let ellipse = text.lines().find(|l| l.contains("<ellipse")).unwrap();
    assert!(ellipse.contains("rx=\"27\""), "{ellipse}");
}
#[test]
fn entity_table_is_the_full_transcription() {
    let table = &*graphviz::common::shape::text::ENTITIES;
    assert_eq!(table.len(), 252, "entities.h carries 252 entries");
    for pair in table.windows(2) {
        assert!(
            pair[0].0.as_bytes() < pair[1].0.as_bytes(),
            "table must stay byte-sorted for the bsearch: {:?} {:?}",
            pair[0],
            pair[1]
        );
    }
    for (name, value) in [
        ("copy", 169),
        ("nbsp", 160),
        ("times", 215),
        ("mdash", 8212),
        ("thetasym", 977),
        ("theta", 952),
        ("amp", 38),
    ] {
        assert_eq!(
            graphviz::common::shape::text::ENTITIES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| *v),
            Some(value),
            "entity {name}"
        );
    }
}
#[test]
fn html_entity_grammar_matches_the_reference() {
    let conv = graphviz::common::shape::text::html_entity_utf8;
    let s = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
    assert_eq!(s(&conv("A&#;B")), "A&B");
    assert_eq!(s(&conv("A&#x;B")), "A&B");
    assert_eq!(s(&conv("A&#0;B")), "A&B");
    assert_eq!(s(&conv("A&#38")), "A&#38");
    assert_eq!(s(&conv("A&#12345678;B")), "A&#12345678;B");
    assert_eq!(
        s(&conv("x&copy;y&times;z&mdash;w&not;")),
        "x\u{a9}y\u{d7}z\u{2014}w\u{ac}"
    );
    assert_eq!(s(&conv("p&thetasym;q&theta;r")), "p&thetasym;q\u{3b8}r");
    assert_eq!(conv("&mdash;"), [0xE2, 0x80, 0x94]);
}
#[test]
fn entity_labels_match_the_reference_document() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\" label=\"A&#;B&#x;C&#0;D&amp;E&lt;\"] b [pos=\"200,0\" label=\"x&copy;y&times;z&mdash;w&not;\"] a->b}",
        "digraph{a [pos=\"0,0\" label=<p&thetasym;q&theta;r&amp;a;s>] b [pos=\"200,0\" label=<x&#169;y&#8212;z&#x263A;w>] a->b}",
    ] {
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
}
#[test]
fn rotate_parses_with_atoi_semantics() {
    for (value, landscape) in [
        ("\"90abc\"", true),
        ("\" 90 \"", true),
        ("\"+90\"", true),
        ("\"90.9\"", true),
        ("\"-90\"", false),
        ("\"8999\"", false),
        ("\"abc\"", false),
        ("\"\"", false),
    ] {
        let source =
            format!("digraph{{rotate={value}; a [pos=\"0,0\"]; b [pos=\"120,0\"]; a -> b}}");
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "rotate={value}");
        let rotated = String::from_utf8_lossy(&ours.stdout).contains("rotate(-90)");
        assert_eq!(
            rotated, landscape,
            "rotate={value}: the rotation flag (atoi==90 semantics)"
        );
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "rotate={value} bytes"
            );
        }
    }
}
#[test]
fn arrow_names_follow_the_reference_grammar() {
    let cases = [
        "none",
        "normal",
        "mpty",
        "bogus",
        "dot",
        "onormal",
        "normaltee",
        "onone",
        "crow",
        "tee",
        "box",
        "diamond",
        "ediamond",
        "open",
        "halfopen",
        "inv",
        "odot",
        "invodot",
        "obox",
        "vee",
        "curve",
        "icurve",
        "lnormal",
        "rnormal",
        "boxbox",
        "crowcrow",
        "dotdot",
    ];
    for value in cases {
        let source = format!(
            "digraph{{a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -> b [arrowhead=\"{value}\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "arrowhead={value}");
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "arrowhead={value}"
            );
        }
    }
    for extra in ["", "dir=both, "] {
        let source = format!(
            "digraph{{a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -> b [{extra}arrowtail=\"dot\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{extra}arrowtail=dot"
            );
        }
    }
    let source = "graph{a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -- b [arrowhead=dot]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    assert!(!String::from_utf8_lossy(&ours.stderr).contains("is not implemented in this build"));
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}
#[test]
fn forcelabels_defaults_true_and_reads_false() {
    let body = "a [pos=\"0,0\"]; b [pos=\"60,0\"]; c [pos=\"30,40\"]; \
                a -> b [label=\"a very long edge label here\"]; \
                a -> c [label=\"another long label\"]; c -> b [label=\"third\"]";
    let forced = format!("digraph{{{body}}}");
    let unforced = format!("digraph{{forcelabels=false; {body}}}");
    let ours = run_dot(&["-Knop1", "-Tsvg"], unforced.as_bytes());
    let ours_forced = run_dot(&["-Knop1", "-Tsvg"], forced.as_bytes());
    let count = |out: &[u8]| {
        let text = String::from_utf8_lossy(out);
        ["a very long edge label here", "another long label", "third"]
            .iter()
            .filter(|l| text.contains(*l))
            .count()
    };
    assert_eq!(count(&ours.stdout), 0, "forcelabels=false drops the labels");
    assert_eq!(
        count(&ours_forced.stdout),
        3,
        "the default forces all three"
    );
    assert_ne!(ours.stdout, ours_forced.stdout, "the pages must differ");
    if let Some(dot) = oracle() {
        for source in [&forced, &unforced] {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(code(&theirs), 0, "{source}");
            let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{source}"
            );
        }
    }
}
#[test]
fn parallel_edge_classes_follow_the_dict_walk() {
    let source = "digraph g1 {\
        \n n1 [pos=\"239,129\"; label=\"n1\"]\
        \n n2 [pos=\"238,58\"; label=\"n2\"]\
        \n n3 [pos=\"237,187\"; label=\"n3\"]\
        \n n4 [pos=\"236,116\"; label=\"n4\"]\
        \n n2 -> n3 [label=\"lab1\"]\
        \n n3 -> n2 [label=\"lab2\"]\
        \n n1 -> n4 [label=\"lab3\"]\
        \n n1 -> n4 [label=\"lab4\"]\
        \n n2 -> n3 [label=\"lab5\"]\
        \n n3 -> n2 [label=\"lab6\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0);
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let mut paths = 0;
    for prim in &rich.prims {
        if let graphviz::rich::Prim::Group { children, .. } = prim {
            for c in children {
                if matches!(c, graphviz::rich::Prim::Path { .. }) {
                    paths += 1;
                }
            }
        }
    }
    assert_eq!(paths, 6, "every edge still draws its own spline");
}
#[test]
fn failed_layout_zeroes_every_parsed_position() {
    let Some(dot) = oracle() else { return };
    for spelling in ["-Knop1", "-Knop2"] {
        for format in ["-Tsvg", "-Tplain"] {
            let source = b"digraph{a; b [pos=\"100,0\"]; a->b}";
            let theirs = run_ref(&dot, &[spelling, format], source);
            assert_eq!(code(&theirs), 1, "{spelling} {format}");
            let ours = run_dot(&[spelling, format], source);
            assert_eq!(code(&ours), 1, "{spelling} {format}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{spelling} {format}"
            );
        }
    }
}
#[test]
fn size_scaling_is_a_boundary_but_a_fitting_size_renders() {
    let body = "a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -> b";
    for size in ["\"1,1\"", "\"100,100\"", "\"8.05,8.05!\""] {
        let source = format!("digraph{{size={size}; {body}}}");
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "size={size} renders since T7a");
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "size={size} bytes"
            );
        }
    }
    let tiny = b"digraph{size=\"0.05,0.05\"; a; b [pos=\"100,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], tiny);
    assert_eq!(code(&ours), 1);
    assert!(
        ours.stdout.is_empty(),
        "16.1.3 skips rendering when layout fails"
    );
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], tiny);
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "tiny-size bytes"
        );
    }
}
#[test]
fn nop2_reuses_edge_pos_splines_and_nop1_routes() {
    let Some(dot) = oracle() else { return };
    let body = "a [pos=\"0,0\"]; b [pos=\"200,100\"]; \
                a -> b [pos=\"s,20,20 e,180,90 20,20 90,40 140,60 180,90\"]";
    let with_plain_edge = format!("digraph{{{body} b -> a [label=\"back\"]}}");
    for (spelling, has_user_spline) in [("-Knop1", false), ("-Knop2", true)] {
        let ours = run_dot(&[spelling, "-Tsvg"], with_plain_edge.as_bytes());
        assert_eq!(code(&ours), 0, "{spelling}");
        let theirs = run_ref(&dot, &[spelling, "-Tsvg"], with_plain_edge.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{spelling}: mixed reuse/route must match the oracle"
        );
        let ours_doc = String::from_utf8_lossy(&ours.stdout);
        let d: Vec<&str> = ours_doc
            .lines()
            .filter(|l| l.contains("<path"))
            .flat_map(|l| l.split("d=\"").skip(1))
            .map(|p| p.split('"').next().expect("closing quote"))
            .collect();
        assert_eq!(d.len(), 2, "{spelling}: two edges, two paths");
        if has_user_spline {
            assert!(
                d.iter().any(|p| p.starts_with("M47,-38C117,-58")),
                "nop2 starts at the translated anchor (20,20): {d:?}"
            );
        } else {
            assert!(
                d.iter().all(|p| !p.starts_with("M47,-38C117,-58")),
                "nop1 routes both edges: {d:?}"
            );
        }
    }
    for spelling in ["-Knop1", "-Knop2"] {
        let source = format!("digraph{{{body}; a -> b [pos=\"1,2 3,4\"]}}");
        let ours = run_dot(&[spelling, "-Tsvg"], source.as_bytes());
        let theirs = run_ref(&dot, &[spelling, "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0);
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{spelling}: malformed pos routes"
        );
    }
}
#[test]
fn xlabel_scan_walks_the_out_edge_dict() {
    let Some(dot) = oracle() else { return };
    let source = "digraph{a [pos=\"0,0\"]; b [pos=\"120,0\"]; c [pos=\"0,120\"]; \
                  a -> c [label=\"L2\"]; a -> b [label=\"L1\"]; b -> c [label=\"L3\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0);
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout)
    );
    let doc = String::from_utf8_lossy(&ours.stdout);
    let l1 = doc.find(">L1<").expect("L1 rendered");
    let l2 = doc.find(">L2<").expect("L2 rendered");
    let ours_order = l1 < l2;
    let b_edge = doc.find("a&#45;&gt;b").expect("a->b group");
    let c_edge = doc.find("a&#45;&gt;c").expect("a->c group");
    assert_eq!(
        ours_order,
        b_edge < c_edge,
        "label order follows the dict walk"
    );
}
#[test]
fn user_spline_extent_grows_the_page() {
    let Some(dot) = oracle() else { return };
    for (points, cy) in [
        ("0,300 30,300 60,300 100,300", "-18"),
        ("0,-300 30,-300 60,-300 100,-300", "-300"),
    ] {
        let source = format!(
            "digraph {{ a [pos=\"0,0\"]; b [pos=\"100,0\"]; \
             a -> b [pos=\"s,0,0 e,100,0 {points}\"] }}"
        );
        let ours = run_dot(&["-Knop2", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{points}");
        let doc = String::from_utf8_lossy(&ours.stdout);
        assert!(
            doc.contains("height=\"326pt\""),
            "{points}: the spline must grow the page, got {doc:?}"
        );
        let ours_cy = doc
            .lines()
            .find(|l| l.contains("<ellipse"))
            .and_then(|l| l.split("cy=\"").nth(1))
            .and_then(|v| v.split('"').next())
            .expect("an ellipse")
            .to_string();
        assert_eq!(ours_cy, cy, "{points}: node placement after translate");
        let theirs = run_ref(&dot, &["-Knop2", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{points}"
        );
    }
}
#[test]
fn arrow_names_keep_accumulated_slots_on_junk_tails() {
    for (value, want) in [
        ("normal ", Ok::<_, ()>(())),
        ("normal junk", Ok::<_, ()>(())),
        ("normal dot", Ok::<_, ()>(())),
        ("dot normal", Ok::<_, ()>(())),
        ("none normal", Ok::<_, ()>(())),
    ] {
        let source = format!(
            "digraph{{a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -> b [arrowhead=\"{value}\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        match want {
            Ok(()) => {
                assert_eq!(code(&ours), 0, "arrowhead={value:?}");
                if let Some(dot) = oracle() {
                    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
                    assert_eq!(
                        String::from_utf8_lossy(&ours.stdout),
                        String::from_utf8_lossy(&theirs.stdout),
                        "arrowhead={value:?}"
                    );
                }
            }
            Err(_) => {
                assert_eq!(code(&ours), 1, "arrowhead={value:?}");
                assert!(ours.stdout.is_empty(), "boundary failures write nothing");
                let stderr = String::from_utf8_lossy(&ours.stderr);
                assert!(
                    stderr.contains("arrow"),
                    "arrowhead={value:?}: the refusal must name the feature, got: {stderr}"
                );
            }
        }
    }
}
#[test]
fn entity_127_emits_c_s_two_byte_form() {
    let source = "digraph{a [pos=\"0,0\" label=\"A&#127;B&#x7f;C\"] b [pos=\"200,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0);
    let raw = ours.stdout.as_slice();
    assert!(
        raw.windows(5).any(|w| w == b"276pt"),
        "the 2-byte forms must widen the label to a 276pt page: {}",
        String::from_utf8_lossy(raw)
    );
    let at = raw
        .windows(3)
        .position(|w| w == [b'A', 0xC1, 0xBF])
        .expect("the overlong 0xC1 0xBF encoding");
    assert_eq!(raw[at + 3], b'B');
    assert_eq!(&raw[at + 4..at + 6], &[0xC1, 0xBF]);
    assert_eq!(raw[at + 6], b'C');
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}
#[test]
fn labeled_self_loop_grows_the_page() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a[pos=\"0,0\"]; a->a [label=\"cccc\"]}",
        "digraph{forcelabels=false; a[pos=\"0,0\"]; a->a [label=\"cccc\"]; b [pos=\"100,0\"]}",
        "digraph{a[pos=\"0,0\"]; a->a [label=\"cccc\"]; a->a [label=\"ddddd\"]; a->a}",
    ] {
        for spelling in ["-Knop1", "-Knop2"] {
            let ours = run_dot(&[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(code(&ours), 0, "{spelling} {source}");
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{spelling} {source}"
            );
        }
    }
    let doc = String::from_utf8_lossy(
        &run_dot(
            &["-Knop1", "-Tsvg"],
            b"digraph{a[pos=\"0,0\"]; a->a [label=\"cccc\"]}",
        )
        .stdout,
    )
    .to_string();
    assert!(doc.contains("width=\"105pt\""), "{doc:?}");
}
#[test]
fn parallel_edges_with_ports_are_separate_classes() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph { a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=n]; a -> b }",
        "digraph { a [pos=\"0,0\", shape=box]; b [pos=\"200,0\"]; a -> b [tailport=n]; a -> b }",
        "digraph { a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=ne, headport=w]; a -> b [tailport=s] }",
        "digraph { a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=w]; b -> a [headport=w]; a -> a [tailport=n, headport=s] }",
        "digraph { a [pos=\"0,0\", shape=diamond]; b [pos=\"200,0\"]; a -> b [tailport=n]; a -> b }",
    ] {
        for spelling in ["-Knop1", "-Knop2"] {
            let ours = run_dot(&[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(code(&ours), 0, "{spelling} {source}");
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{spelling} {source}"
            );
        }
    }
}
#[test]
fn scale_and_viewport_fitting_follows_the_reference() {
    let body = "a [pos=\"0,0\"]; b [pos=\"120,0\"]; a -> b";
    let scaled = format!("digraph{{scale=\"0.5\"; {body}}}");
    let ours = run_dot(&["-Knop1", "-Tsvg"], scaled.as_bytes());
    assert_eq!(code(&ours), 0, "scale under nop1");
    assert!(
        String::from_utf8_lossy(&ours.stdout).contains("width=\"122pt\""),
        "scale under nop1 rescales the page"
    );
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], scaled.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "scale under nop1"
        );
    }
    let ours = run_dot(&["-Knop2", "-Tsvg"], scaled.as_bytes());
    assert_eq!(code(&ours), 0, "scale under nop2 is inert");
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop2", "-Tsvg"], scaled.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
    for spelling in ["-Knop1", "-Knop2"] {
        let source = format!("digraph{{viewport=\"100,100\"; {body}}}");
        let ours = run_dot(&[spelling, "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "viewport {spelling}");
        assert!(
            String::from_utf8_lossy(&ours.stdout).contains("width=\"100pt\" height=\"100pt\""),
            "viewport {spelling} resizes the page"
        );
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "viewport {spelling}"
            );
        }
    }
    for value in ["\"1,1\"", "\"0\"", "\"junk\"", "\"\""] {
        let source = format!("digraph{{scale={value}; {body}}}");
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "scale={value}");
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "scale={value}"
            );
        }
    }
}
#[test]
fn overlap_ortho_modes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let body = "a [pos=\"0,0!\"]; b [pos=\"8,3!\"]; c [pos=\"4,5!\"]; \
                a -> b; b -> c; a -> c";
    for mode in [
        "ortho",
        "orthoxy",
        "orthoyx",
        "ortho_yx",
        "portho",
        "porthoxy",
        "porthoyx",
        "portho_yx",
    ] {
        for spelling in ["-Knop1", "-Knop2"] {
            for format in ["-Tsvg", "-Tplain"] {
                let source = format!("digraph G {{ overlap={mode}; {body} }}");
                let ours = run_dot(&[spelling, format], source.as_bytes());
                let theirs = run_ref(&dot, &[spelling, format], source.as_bytes());
                assert_eq!(code(&ours), code(&theirs), "{mode} {spelling} {format}");
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{mode} {spelling} {format}"
                );
                assert_eq!(
                    String::from_utf8_lossy(&ours.stderr),
                    String::from_utf8_lossy(&theirs.stderr),
                    "{mode} {spelling} {format}"
                );
            }
        }
    }
}
#[test]
fn overlap_vpsc_matches_the_reference() {
    let Some(dot) = oracle() else { return };
    let body = "node [shape=box]; \
                a [pos=\"0,0!\"]; b [pos=\"9,5!\"]; c [pos=\"12,8!\"]; \
                d [pos=\"3,10!\"]; e [pos=\"6,2!\"]; \
                a -- b; b -- c; c -- d; d -- e; e -- a";
    for sep in ["", "-Gsep=+8", "-Gsep=+0.05", "-Gesep=+0.2", "-Gsep=-4"] {
        for spelling in ["-Knop1", "-Knop2"] {
            for format in ["-Tsvg", "-Tplain", "-Tdot", "-Tcanon"] {
                let source = format!("graph G {{ overlap=vpsc; {body} }}");
                let mut args = vec![spelling, format];
                if !sep.is_empty() {
                    args.push(sep);
                }
                let ours = run_dot(&args, source.as_bytes());
                let theirs = run_ref(&dot, &args, source.as_bytes());
                assert_eq!(code(&ours), code(&theirs), "vpsc {sep} {spelling} {format}");
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "vpsc {sep} {spelling} {format}"
                );
                assert_eq!(
                    String::from_utf8_lossy(&ours.stderr),
                    String::from_utf8_lossy(&theirs.stderr),
                    "vpsc {sep} {spelling} {format}"
                );
            }
        }
    }
}
#[test]
fn nan_pos_terminates_and_matches_the_reference() {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let source = b"digraph{a [pos=\"nan,0\"]; b [pos=\"100,0\"]; a -> b}";
    for format in ["-Tplain", "-Tsvg"] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
            .args(["-Knop1", format])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn dot");
        {
            let mut stdin = child.stdin.take().expect("piped stdin");
            stdin.write_all(source).expect("write graph");
        }
        let started = Instant::now();
        let status = loop {
            match child.try_wait().expect("wait for dot") {
                Some(status) => break status,
                None => {
                    assert!(
                        started.elapsed() < Duration::from_secs(20),
                        "{format}: nan pos must not hang the renderer"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        assert_eq!(status.code(), Some(0), "{format}");
        let mut out = Vec::new();
        child
            .stdout
            .take()
            .expect("piped stdout")
            .read_to_end(&mut out)
            .expect("read stdout");
        let text = String::from_utf8_lossy(&out).to_string();
        if format == "-Tplain" {
            assert!(text.contains("node a nan 0.25"), "{text:?}");
        } else {
            assert_eq!(
                text.matches("<ellipse").count(),
                1,
                "the NaN node is omitted entirely: {text:?}"
            );
            assert!(!text.contains("nan"), "{text:?}");
        }
        if let Some(dot) = oracle() {
            let theirs = run_ref(&dot, &["-Knop1", format], source);
            assert_eq!(text, String::from_utf8_lossy(&theirs.stdout), "{format}");
        }
    }
}
#[test]
fn self_arc_routers_follow_the_port_sides() {
    let Some(dot) = oracle() else { return };
    let cases = [
        (
            "digraph{a [pos=\"0,0\"]; a -> a [tailport=n, headport=w]}",
            80,
        ),
        (
            "digraph{a [pos=\"0,0\"]; a -> a [tailport=w, headport=n]}",
            80,
        ),
        (
            "digraph{a [pos=\"0,0\"]; a -> a [tailport=e, headport=w]}",
            85,
        ),
        (
            "digraph{a [pos=\"0,0\"]; a -> a [tailport=n, headport=s]}",
            80,
        ),
    ];
    for (source, page) in &cases {
        for spelling in ["-Knop1", "-Knop2"] {
            let ours = run_dot(&[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(code(&ours), 0, "{spelling} {source}");
            let doc = String::from_utf8_lossy(&ours.stdout).to_string();
            assert!(
                doc.contains(&format!("width=\"{page}pt\"")),
                "{source}: expected page {page}pt, got {doc:?}"
            );
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], source.as_bytes());
            assert_eq!(
                doc,
                String::from_utf8_lossy(&theirs.stdout),
                "{spelling} {source}"
            );
        }
    }
}
#[test]
fn scale_is_inert_below_two_nodes() {
    let source = "digraph{scale=\"0.5\"; a [pos=\"0,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    assert!(!String::from_utf8_lossy(&ours.stderr).contains("scale attribute"));
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}
#[test]
fn unchanged_viewport_renders_normally() {
    let source = "digraph{viewport=\"262\"; a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=n]; a -> b}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}
#[test]
fn self_arc_one_dyna_port_routes_right() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=n, headport=_]}",
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=_, headport=n]}",
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=ne, headport=_]}",
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=_, headport=sw]}",
    ] {
        for spelling in ["-Knop1", "-Knop2"] {
            for format in ["-Tsvg", "-Tplain"] {
                let ours = run_dot(&[spelling, format], source.as_bytes());
                assert_eq!(code(&ours), 0, "{spelling} {format} {source}");
                let theirs = run_ref(&dot, &[spelling, format], source.as_bytes());
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{spelling} {format} {source}"
                );
            }
        }
    }
}
#[test]
fn unrecognized_compass_renders_and_matches() {
    let Some(dot) = oracle() else { return };
    let source = "digraph{a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=nx]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0);
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout)
    );
}
#[test]
fn plain_box_compass_ports_are_exact() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\", shape=box]; b [pos=\"200,0\"]; a -> b [tailport=n]}",
        "digraph{a [pos=\"0,0\", shape=rectangle]; b [pos=\"200,0\"]; a -> b [tailport=w]}",
    ] {
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
}
fn assert_port_case(dot: &Path, source: &str, check_stderr: bool) {
    for engine in ["-Knop1", "-Knop2"] {
        let ours = run_dot(&[engine, "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{engine} {source}");
        let theirs = run_ref(dot, &[engine, "-Tsvg"], source.as_bytes());
        assert_eq!(code(&theirs), 0, "{engine} {source}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{engine} {source}"
        );
        if check_stderr {
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "stderr: {engine} {source}"
            );
        }
    }
}
const RECORD_LABEL: &str = r#"shape=record, label="{<f>p|<g>q}""#;
#[test]
fn record_compass_ports_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let non_self = [
        ("n", "n", true),
        ("ne", "sw", true),
        ("s", "_", true),
        ("_", "ne", true),
        ("zz", "zz", true),
        ("zz", "f", true),
        ("_x", "n", true),
    ];
    for (tail, head, stderr) in non_self {
        assert_port_case(
            &dot,
            &format!(
                "digraph{{a [pos=\"0,0\", {RECORD_LABEL}]; b [pos=\"200,0\", {RECORD_LABEL}]; a -> b [tailport={tail}, headport={head}, label=\"x\"]}}"
            ),
            stderr,
        );
    }
    let self_arcs = [
        ("n", "n", true),
        ("ne", "ne", true),
        ("_", "s", true),
        ("zz", "zz", true),
        ("zz", "f", true),
        ("_x", "_x", true),
    ];
    for (tail, head, stderr) in self_arcs {
        assert_port_case(
            &dot,
            &format!(
                "digraph{{a [pos=\"0,0\", {RECORD_LABEL}]; a -> a [tailport={tail}, headport={head}]}}"
            ),
            stderr,
        );
    }
}
#[test]
fn record_filled_keeps_its_pencolor_stroke() {
    let Some(dot) = oracle() else { return };
    for src in [
        r#"digraph{a[pos="0,0", shape=record,style=filled,fillcolor=palegreen,label="x|y"]}"#,
        r#"digraph{a[pos="0,0", shape=Mrecord,style=filled,fillcolor=palegreen,label="<p1> x|<p2> y"]}"#,
        r#"digraph{a[pos="0,0", shape=record,style="rounded,filled",fillcolor=lightblue,label="x|y"]}"#,
        r#"digraph{a[pos="0,0", shape=record,style=filled,pencolor=blue,fillcolor=lightgreen,label="x"]}"#,
        r#"digraph{a[pos="0,0", shape=record,label="x|y"]}"#,
        r#"digraph{a[pos="0,0", shape=plaintext,style=filled,fillcolor=lightblue,label="x"]}"#,
        r#"digraph{a[pos="0,0", shape=box,peripheries=0,style=filled,fillcolor=lightblue,label="x"]}"#,
    ] {
        assert_port_case(&dot, src, true);
    }
}
#[test]
fn chk_port_colon_split_matches_the_reference() {
    let Some(dot) = oracle() else { return };
    let poly_cases = [
        ("n:e", "n:e", true),
        (":e", ":e", true),
        ("nx:e", "nx:e", true),
        ("n:", "n:", true),
        (":", ":", true),
        ("n:e:x", "n:e:x", true),
        ("ne:", "ne:", true),
    ];
    for (tail, head, stderr) in poly_cases {
        assert_port_case(
            &dot,
            &format!(
                "digraph{{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"{tail}\", headport=\"{head}\"]}}"
            ),
            stderr,
        );
    }
    let record_cases = [
        ("f:n", "g:s", true),
        ("zz:n", "zz:n", true),
        ("f:", "f:", true),
        ("zz:", "zz:", true),
    ];
    for (tail, head, stderr) in record_cases {
        assert_port_case(
            &dot,
            &format!(
                "digraph{{a [pos=\"0,0\", {RECORD_LABEL}]; b [pos=\"100,0\", {RECORD_LABEL}]; a -> b [tailport=\"{tail}\", headport=\"{head}\"]}}"
            ),
            stderr,
        );
    }
}
#[test]
fn edge_title_and_label_e_follow_chkport() {
    let Some(dot) = oracle() else { return };
    let source = "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"n:e\", headport=\"s:w\", label=\"\\E\"]}";
    assert_port_case(&dot, source, true);
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    let doc = String::from_utf8_lossy(&ours.stdout);
    assert!(doc.contains("<title>a:e&#45;&gt;b:w</title>"), "{doc}");
    assert!(
        doc.contains("font-size=\"14.00\">a&#45;&gt;b</text>"),
        "{doc}"
    );
}
#[test]
fn port_warning_lines_use_chkport_name() {
    let Some(dot) = oracle() else { return };
    let cases = [
        (
            "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=nx, headport=junkx]}",
            "Warning: node a, port nx unrecognized\nWarning: node b, port junkx unrecognized\n",
        ),
        (
            "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"nx:e\", headport=\"junkx:e\"]}",
            "Warning: node a, port nx unrecognized\nWarning: node b, port junkx unrecognized\n",
        ),
        (
            "digraph{a [pos=\"0,0\", shape=record, label=\"{<f>p|<g>q}\"]; a -> a [tailport=zz, headport=zz]}",
            "Warning: node a, port zz unrecognized\nWarning: node a, port zz unrecognized\n",
        ),
        (
            "digraph{a [pos=\"0,0\", shape=record, label=\"{<f>p|<g>q}\"]; a -> a [tailport=\"zz:n\", headport=\"zz:n\"]}",
            "Warning: node a, port zz unrecognized\nWarning: node a, port zz unrecognized\n",
        ),
        (
            "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"n:e\"]}",
            "",
        ),
    ];
    for (source, expected) in cases {
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&theirs.stderr),
            expected,
            "oracle stderr: {source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            expected,
            "our stderr: {source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
}
#[test]
fn self_right_pair_y_equality_flips_sgn() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\", shape=box, width=1, height=0.5]; a -> a [tailport=ne, headport=n]}",
        "digraph{a [pos=\"0,0\", shape=box, width=1, height=0.5]; a -> a [tailport=s, headport=se]}",
        "digraph{a [pos=\"0,0\", shape=rectangle]; a -> a [tailport=ne, headport=n]}",
    ] {
        for engine in ["-Knop1", "-Knop2"] {
            for format in ["-Tsvg", "-Tplain"] {
                let ours = run_dot(&[engine, format], source.as_bytes());
                assert_eq!(code(&ours), 0, "{engine} {format} {source}");
                let theirs = run_ref(&dot, &[engine, format], source.as_bytes());
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{engine} {format} {source}"
                );
            }
        }
    }
}
fn assert_escape_case(dot: &Path, source: &str, plain_deterministic: bool) {
    for engine in ["-Knop1", "-Knop2"] {
        let ours = run_dot(&[engine, "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{engine} svg {source}");
        let theirs = run_ref(dot, &[engine, "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{engine} svg {source}"
        );
        let ours = run_dot(&[engine, "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{engine} plain {source}");
        let theirs = run_ref(dot, &[engine, "-Tplain"], source.as_bytes());
        if plain_deterministic {
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{engine} plain {source}"
            );
        }
    }
}
#[test]
fn node_label_escapes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let cases = [
        ("x\\Ty", true),
        ("x\\Hy", true),
        ("x\\Lz", false),
        ("x\\Gy", true),
        ("a\\Nb", false),
        ("a\\Eb", false),
        ("a\\\\b", true),
        ("a\\bb", true),
        ("aaaa\\bbbbbbb", true),
        ("aaaaaa  bbbbbb", true),
        ("aaaaaa\\ bbbbbb", true),
    ];
    for (label, deterministic) in cases {
        assert_escape_case(
            &dot,
            &format!("digraph{{a [pos=\"0,0\", label=\"{label}\"]; b [pos=\"100,0\"]}}"),
            deterministic,
        );
    }
    let ours = run_dot(
        &["-Knop1", "-Tsvg"],
        b"digraph{a [pos=\"0,0\", label=\"x\\Ty\\Hy\\Lz\"]}",
    );
    let doc = String::from_utf8_lossy(&ours.stdout);
    assert!(doc.contains(">xTyHyLz</text>"), "{doc}");
    let ours = run_dot(
        &["-Knop1", "-Tsvg"],
        b"digraph{a [pos=\"0,0\", label=\"a\\\\b\"]}",
    );
    let doc = String::from_utf8_lossy(&ours.stdout);
    assert!(doc.contains(">a\\b</text>"), "{doc}");
}
#[test]
fn edge_label_escapes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let cases = [
        ("x\\Ny", true),
        ("x\\Ly", true),
        ("x\\Gy", true),
        ("a\\\\b", true),
        ("a\\b c", true),
        ("x\\Ty", false),
    ];
    for (label, deterministic) in cases {
        assert_escape_case(
            &dot,
            &format!("digraph{{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [label=\"{label}\"]}}"),
            deterministic,
        );
    }
}
#[test]
fn record_label_escapes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let cases = [
        "x\\Ty",
        "{<f>x\\Ny|z\\H}",
        "a\\|b",
        "{a|{b\\|c|d}|e}",
        "a\\\\b|c",
        "{<f>p\\G|<g>q\\E}",
        "aaaa\\bbbbbbb|x",
    ];
    for label in cases {
        assert_escape_case(
            &dot,
            &format!("digraph{{a [pos=\"0,0\", shape=record, label=\"{label}\"]}}"),
            true,
        );
    }
}
#[test]
fn record_bad_compass_warns_and_matches() {
    let Some(dot) = oracle() else { return };
    let record = r#"shape=record, label="{<f>p|<g>q}""#;
    let cases = [
        (
            format!(
                "digraph{{a [pos=\"0,0\", {record}]; b [pos=\"100,0\", {record}]; a -> b [tailport=\"f:zz\", headport=\"g:q\"]}}"
            ),
            "Warning: node a, port f, unrecognized compass point 'zz' - ignored\n\
             Warning: node b, port g, unrecognized compass point 'q' - ignored\n",
        ),
        (
            format!("digraph{{a [pos=\"0,0\", {record}]; a -> a [tailport=\"f:zz\", headport=f]}}"),
            "Warning: node a, port f, unrecognized compass point 'zz' - ignored\n",
        ),
        (
            format!(
                "digraph{{a [pos=\"0,0\", {record}]; b [pos=\"100,0\", {record}]; a -> b [tailport=\"f:n\", headport=\"g:s\"]}}"
            ),
            "",
        ),
    ];
    for (source, expected) in cases {
        let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&theirs.stderr),
            expected,
            "oracle stderr: {source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            expected,
            "our stderr: {source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
    let source = "digraph{table [pos=\"0,0\", label=<<TABLE BORDER=\"0\" CELLBORDER=\"0\"><TR><TD PORT=\"r2\">2</TD></TR></TABLE>>]; b [pos=\"100,0\"]; table -> b [tailport=\"r2:zz\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        "Warning: node table, port r2, unrecognized compass point 'zz' - ignored\n",
        "{source}"
    );
    assert!(
        String::from_utf8_lossy(&theirs.stderr)
            .contains("Warning: node table, port r2, unrecognized compass point 'zz' - ignored"),
        "{source}"
    );
}
#[test]
fn svg_anchors_match_the_reference() {
    let Some(dot) = oracle() else { return };
    for src in [
        "digraph{a [href=\"u\"]}",
        "digraph{a [href=\"u\" target=\"tg\"]}",
        "digraph{a [tooltip=\"tt\"]}",
        "digraph{a [label=<<TABLE HREF=\"u\"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>]}",
        "digraph G {href=\"gu\"; a [label=<<TABLE HREF=\"u\"><TR><TD ID=\"c1\" HREF=\"cu\">x</TD></TR></TABLE>>]}",
        "digraph { a [URL=\"http://x\"]; a -> b [headlabel=<<TABLE HREF=\"y\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>] }",
        "digraph { a [URL=\"http://x\", label=<<TABLE><TR><TD TITLE=\"t\">hi</TD></TR></TABLE>>]; }",
        "digraph { a -> b [URL=\"http://e\", label=\"x\"]; }",
        "digraph { a [label=<<TABLE BORDER=\"1\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>]; }",
        "digraph { a -> b [headlabel=<<TABLE HREF=\"y\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>, headURL=\"http://h\"]; }",
        "digraph { a [label=<<TABLE STYLE=\"invis\" HREF=\"y\"><TR><TD>hi</TD></TR></TABLE>>]; }",
        "digraph { a [label=<<TABLE HREF=\"u1\"><TR><TD>x</TD></TR></TABLE>>]; b [label=<<TABLE HREF=\"u2\"><TR><TD>y</TD></TR></TABLE>>]; }",
        "digraph G {label=<<TABLE HREF=\"gu\"><TR><TD>gl</TD></TR></TABLE>>; a;}",
        "digraph { a [label=<<TABLE HREF=\"outer\"><TR><TD><TABLE TITLE=\"inner\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        "digraph { a [label=<<TABLE TITLE=\"ot\"><TR><TD><TABLE TARGET=\"t\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        "digraph { a [label=<<TABLE HREF=\"u\"><TR><TD><TABLE TARGET=\"t\"><TR><TD><TABLE TARGET=\"t2\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE></TD></TR></TABLE>>]; }",
        "digraph { a [tooltip=\"nt\", label=<<TABLE TITLE=\"ot\"><TR><TD><TABLE TARGET=\"t\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        "digraph { a [id=\"x\\N\", URL=\"http://u\"]; }",
        "digraph { a -> b [id=\"y\\\\N\", URL=\"u\"]; }",
    ] {
        let ours = run_dot(&["-Tsvg"], src.as_bytes());
        assert_eq!(code(&ours), 0, "{src}");
        let theirs = run_ref(&dot, &["-Tsvg"], src.as_bytes());
        assert_eq!(code(&theirs), 0, "{src}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{src}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{src}"
        );
    }
}
#[test]
fn draw_diagnostics_reach_every_writer() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph { a [style=filled, fillcolor=\"red;x:blue\"]; }",
        "digraph { subgraph cluster_x { style=striped; fillcolor=\"red;x:blue\"; c } }",
        "digraph { a [style=filled, fillcolor=\"red;0.5:blue\"]; }",
        "digraph { subgraph cluster_x { style=filled; fillcolor=\"red;0.5:blue\"; c } }",
        "digraph { a [style=filled, fillcolor=nosuchcolor]; }",
        "digraph { a -> b [color=nosuchcolor]; }",
        "digraph { subgraph cluster_x { color=nosuchcolor; c } }",
        "digraph { bgcolor=nosuchcolor; a }",
        "digraph { colorscheme=nosuchscheme; a [color=transparent] }",
        "digraph { colorscheme=nosuchscheme; a }",
        "digraph { a [style=invis, color=nosuchcolor] }",
        "digraph { a -> b [color=\"red;x:blue\"]; }",
        "digraph { a -> b [color=\"red;0.5:blue\"]; }",
        "digraph { a -> b [color=\"red:blue\"]; }",
        "digraph { a -> b [color=\"red;x:blue\"]; c [style=filled, fillcolor=nosuchcolor] }",
        "digraph { bgcolor=nosuchbg; a [color=nosuchnode] }",
        "digraph { a [shape=box, style=striped, fillcolor=\"red:blue\"]; }",
        "digraph { a [shape=box, style=striped, fillcolor=\"red;0.3:blue;0.3:green\"]; }",
        "digraph { a [shape=box, style=striped, fillcolor=\"red;x:blue\"]; }",
        "digraph { a [style=striped]; }",
        "digraph { a -> b [style=rounded]; }",
        "digraph { a [style=weird]; }",
        "digraph { a [shape=box, style=wedged]; }",
        "digraph { a [style=filled, fillcolor=\"red;0.5:green;0.3:blue\"]; }",
        "digraph { a [style=filled, fillcolor=\"red;0.5:green;0.9:blue\"]; }",
        "digraph { a [style=filled, fillcolor=\"red;\"]; }",
    ];
    for fmt in ["svg", "dot", "canon", "plain", "gv"] {
        let flag = format!("-T{fmt}");
        for src in sources {
            let ours = run_dot(&[&flag], src.as_bytes());
            let theirs = run_ref(&dot, &[&flag], src.as_bytes());
            assert_eq!(code(&ours), code(&theirs), "{fmt} {src}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{fmt} {src}"
            );
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{fmt} {src}"
            );
        }
    }
}
#[test]
fn cluster_draw_diagnostics_precede_objects() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; style=\"zzz,filled\"; fillcolor=red; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; color=nosuchcolor] }",
        "digraph { subgraph cluster_o { bb=\"0,0,100,50\"; style=zzz; color=nosuch1; subgraph cluster_i { bb=\"0,0,40,20\"; fillcolor=nosuch2; label=\"x\"; i [pos=\"10,10!\"] }; o [pos=\"50,10!\"] }; n [pos=\"90,10!\"; fillcolor=nosuch3] }",
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; style=striped; fillcolor=\"red;x:blue\"; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; color=nosuchcolor] }",
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; label=\"L\"; fontcolor=nosuch4; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; fillcolor=nosuch5; style=filled] }",
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; label=<<TABLE BGCOLOR=\"nosuchhtml\"><TR><TD>x</TD></TR></TABLE>>; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; fillcolor=nosuch5; style=filled] }",
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; label=<<TABLE BORDER=\"2\" COLOR=\"nosuchborder\"><TR><TD BGCOLOR=\"red:blue\">x</TD></TR></TABLE>>; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; fillcolor=nosuch5; style=filled] }",
    ];
    for engine in ["-Kdot", "-Knop1"] {
        for fmt in ["svg", "plain"] {
            let flag = format!("-T{fmt}");
            for src in sources {
                let ours = run_dot(&[engine, flag.as_str()], src.as_bytes());
                let theirs = run_ref(&dot, &[engine, flag.as_str()], src.as_bytes());
                assert_eq!(code(&ours), code(&theirs), "{engine} {fmt} {src}");
                assert_eq!(
                    String::from_utf8_lossy(&ours.stderr),
                    String::from_utf8_lossy(&theirs.stderr),
                    "{engine} {fmt} {src}"
                );
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{engine} {fmt} {src}"
                );
            }
        }
    }
}
#[test]
fn arrow_name_notice_precedes_render_diagnostics() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph{n0[style=striped,color=\"red;0.5:green;0.3:blue\"]; n0->n1[arrowhead=zzz]}",
        "digraph{a->b[arrowhead=zzz]}",
        "digraph{a[pos=\"0,0!\"];b[pos=\"72,0!\"];a->b[arrowhead=zzz;pos=\"e,72,0 0,0 72,0\"]}",
    ];
    for engine in [
        "-Kdot",
        "-Kneato",
        "-Kfdp",
        "-Kcirco",
        "-Ktwopi",
        "-Kosage",
        "-Kpatchwork",
        "-Knop1",
        "-Knop2",
    ] {
        for fmt in ["svg", "dot"] {
            let flag = format!("-T{fmt}");
            for src in sources {
                let ours = run_dot(&[engine, flag.as_str()], src.as_bytes());
                let theirs = run_ref(&dot, &[engine, flag.as_str()], src.as_bytes());
                assert_eq!(code(&ours), code(&theirs), "{engine} {fmt} {src}");
                assert_eq!(
                    String::from_utf8_lossy(&ours.stderr),
                    String::from_utf8_lossy(&theirs.stderr),
                    "{engine} {fmt} {src}"
                );
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{engine} {fmt} {src}"
                );
            }
        }
    }
}
#[test]
fn wedged_ellipse_draws() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph{a[style=wedged,fillcolor=\"red:blue\"]}",
        "digraph{a[style=wedged,fillcolor=\"red;0.3:blue;0.3:green\"]}",
        "digraph{a[style=wedged,fillcolor=\"red:blue:green:yellow\"]}",
        "digraph{a[style=wedged;peripheries=0;fillcolor=\"green:yellow\"]; b[shape=doublecircle;style=wedged;fillcolor=\"red:blue\"]}",
        "digraph{a[shape=circle,style=wedged,fillcolor=\"red;x:blue\"]}",
        "digraph{a[style=wedged,fillcolor=\"red;0.5:blue;0.5\"]}",
        "digraph{a[shape=hexagon,style=wedged,fillcolor=\"red:blue\"]; b[shape=point,style=wedged,fillcolor=\"red:blue\"]}",
        "digraph{bgcolor=lightyellow; a[style=wedged]}",
        "digraph{a[style=wedged]; b[style=filled,fillcolor=blue]; c[style=wedged]}",
        "digraph{a[shape=ellipse,width=6,height=0.5,style=wedged,fillcolor=\"red:blue:green\"]}",
    ];
    for fmt in ["svg", "dot", "plain"] {
        let flag = format!("-T{fmt}");
        for src in sources {
            let ours = run_dot(&[flag.as_str()], src.as_bytes());
            let theirs = run_ref(&dot, &[flag.as_str()], src.as_bytes());
            assert_eq!(code(&ours), code(&theirs), "{fmt} {src}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{fmt} {src}"
            );
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{fmt} {src}"
            );
        }
    }
}
#[test]
fn tapered_edge_draws() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph{a->b[style=tapered]}",
        "digraph{a->b[style=tapered;dir=both]}",
        "digraph{a->b[style=tapered;dir=back]}",
        "graph{a--b[style=tapered]}",
        "digraph{a->b->c; a->c[style=tapered]}",
        "digraph{a->b[style=tapered;color=\"red:blue\"]}",
        "digraph{a->b[style=tapered,bold;penwidth=3;color=green;fillcolor=yellow]}",
        "digraph{a->a[style=tapered]}",
        "digraph{a->b[style=\"tapered,dashed\";label=\"e\"]}",
    ];
    for engine in ["-Kdot", "-Knop1"] {
        for fmt in ["svg", "plain"] {
            let flag = format!("-T{fmt}");
            for src in sources {
                let ours = run_dot(&[engine, flag.as_str()], src.as_bytes());
                let theirs = run_ref(&dot, &[engine, flag.as_str()], src.as_bytes());
                assert_eq!(code(&ours), code(&theirs), "{engine} {fmt} {src}");
                assert_eq!(
                    String::from_utf8_lossy(&ours.stderr),
                    String::from_utf8_lossy(&theirs.stderr),
                    "{engine} {fmt} {src}"
                );
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&theirs.stdout),
                    "{engine} {fmt} {src}"
                );
            }
        }
    }
}
#[test]
fn image_nodes_draw_and_size() {
    let Some(dot) = oracle() else { return };
    let dir = std::env::temp_dir().join(format!("gvimg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, bytes: &[u8]| -> String {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    };
    let mut png = vec![0u8; 33];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[16..20].copy_from_slice(&32u32.to_be_bytes());
    png[20..24].copy_from_slice(&16u32.to_be_bytes());
    let png = write("a.png", &png);
    let mut gif = vec![0u8; 30];
    gif[..6].copy_from_slice(b"GIF89a");
    gif[6..8].copy_from_slice(&40u16.to_le_bytes());
    gif[8..10].copy_from_slice(&30u16.to_le_bytes());
    let gif = write("a.gif", &gif);
    let mut bmp = vec![0u8; 32];
    bmp[..2].copy_from_slice(b"BM");
    bmp[18..20].copy_from_slice(&50u16.to_le_bytes());
    bmp[22..24].copy_from_slice(&60u16.to_le_bytes());
    let bmp = write("a.bmp", &bmp);
    let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00];
    jpg.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
    jpg.extend_from_slice(&80u16.to_be_bytes());
    jpg.extend_from_slice(&70u16.to_be_bytes());
    jpg.extend_from_slice(&[0u8; 12]);
    let jpg = write("a.jpg", &jpg);
    let mut badjpg = vec![0xff, 0xd8, 0xff];
    badjpg.extend_from_slice(&[0xff; 17]);
    let badjpg = write("bad.jpg", &badjpg);
    let svg = write("a.svg", b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"20\"><rect/></svg>\n");
    let svgb = write("v.svg", b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 33 44\"><rect/></svg>\n");
    let svgu = write(
        "u.svg",
        b"<?xml version=\"1.0\"?>\n<svg width=\"1in\" height=\"0.5in\"><rect/></svg>\n",
    );
    let mut webp = vec![0u8; 40];
    webp[..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    webp[26..28].copy_from_slice(&15u16.to_le_bytes());
    webp[28..30].copy_from_slice(&16u16.to_le_bytes());
    let webp = write("a.webp", &webp);
    let mut ico = vec![0u8; 40];
    ico[..4].copy_from_slice(b"\x00\x00\x01\x00");
    ico[6] = 24;
    ico[7] = 25;
    let ico = write("a.ico", &ico);
    let pdf = write(
        "a.pdf",
        b"%PDF-1.4\n1 0 obj\n<< /Type /Page /MediaBox [0 0 120 130] >>\nendobj\n",
    );
    let ps = write(
        "a.ps",
        b"%!PS-Adobe-3.0\n%%BoundingBox: 10 20 110 140\nshowpage\n",
    );
    let eps = write(
        "a.eps",
        b"\xc5\xd0\xd3\xc6\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
    );
    let txt = write("a.txt", b"hello world this is not an image at all\n");
    let cases = [
        format!("digraph{{ a [image=\"{png}\"]; }}"),
        format!("digraph{{ a [image=\"{gif}\"]; }}"),
        format!("digraph{{ a [image=\"{jpg}\"]; }}"),
        format!("digraph{{ a [image=\"{svg}\"]; }}"),
        format!("digraph{{ a [image=\"{svgb}\"]; }}"),
        format!("digraph{{ a [image=\"{svgu}\"]; }}"),
        format!("digraph{{ a [image=\"{bmp}\"]; }}"),
        format!("digraph{{ a [image=\"{webp}\"]; }}"),
        format!("digraph{{ a [image=\"{ico}\"]; }}"),
        format!("digraph{{ a [image=\"{pdf}\"]; }}"),
        format!("digraph{{ a [image=\"{ps}\"]; }}"),
        format!("digraph{{ a [image=\"{eps}\"]; }}"),
        format!("digraph{{ a [image=\"{badjpg}\"]; }}"),
        format!("digraph{{ a [image=\"{txt}\"]; }}"),
        "digraph{ a [image=\"/nope/x.png\"]; }".to_string(),
        "digraph{ a [image=\"\"]; }".to_string(),
        format!("digraph{{ a [shape=custom, shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=box, shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=record, label=\"x|y\", shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=point, image=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=record, label=\"x|y\", image=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=foo, image=\"{gif}\"]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagescale=true, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagescale=width, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagescale=both, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagepos=bl, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagepos=tr, width=3, height=2]; }}"),
        format!("graph [dpi=150]; digraph{{ a [image=\"{png}\"]; }}"),
        format!("digraph{{ rotate=90; a [image=\"{png}\"]; }}"),
        format!("digraph{{ a [pos=\"10,10!\", image=\"{gif}\"]; b [pos=\"100,100!\"]; a->b; }}"),
        format!(
            "digraph{{ subgraph cluster_x {{ a [image=\"{gif}\"]; }} b [image=\"{gif}\"]; a->b [label=\"e\"]; }}"
        ),
    ];
    for src in &cases {
        for (engine, fmt) in [
            ("-Kdot", "-Tsvg"),
            ("-Kdot", "-Tplain"),
            ("-Kdot", "-Tdot"),
            ("-Knop1", "-Tsvg"),
            ("-Kneato", "-Tsvg"),
        ] {
            let ours = run_dot(&[engine, fmt], src.as_bytes());
            let theirs = run_ref(&dot, &[engine, fmt], src.as_bytes());
            assert_eq!(code(&ours), code(&theirs), "{engine} {fmt} {src}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{engine} {fmt} {src}"
            );
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{engine} {fmt} {src}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn svg_inline_drops_only_the_standalone_header() {
    let Some(dot) = oracle() else { return };
    let sources = [
        "digraph G { a -> b }\n",
        "digraph G { graph [stylesheet=\"x.css\"]; a [URL=\"u\"]; a -> b }\n",
        "digraph G { subgraph cluster_x { label=\"c\"; a } b }\n",
        "digraph G { a [shape=plaintext, label=<<TABLE><TR><TD>x</TD></TR></TABLE>>] }\n",
    ];
    for src in sources {
        for args in [
            ["-Kdot", "-Tsvg_inline"],
            ["-Kneato", "-Tsvg_inline"],
            ["-Knop1", "-Tsvg_inline"],
            ["-Kfdp", "-Tsvg_inline"],
        ] {
            let ours = run_dot(&args, src.as_bytes());
            let theirs = run_ref(&dot, &args, src.as_bytes());
            assert_eq!(code(&ours), code(&theirs), "{args:?} {src}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{args:?} {src}"
            );
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{args:?} {src}"
            );
        }
        let full = run_dot(&["-Kdot", "-Tsvg"], src.as_bytes());
        let inline = run_dot(&["-Kdot", "-Tsvg_inline"], src.as_bytes());
        let full = String::from_utf8_lossy(&full.stdout).to_string();
        let inline = String::from_utf8_lossy(&inline.stdout).to_string();
        assert!(!inline.contains("<?xml version"), "{src}");
        assert!(!inline.contains("<!DOCTYPE svg"), "{src}");
        assert!(
            !inline.contains("xmlns=\"http://www.w3.org/2000/svg\""),
            "{src}"
        );
        assert!(!inline.contains("<?xml-stylesheet"), "{src}");
        assert!(inline.starts_with("<!-- Generated by "), "{src}");
        let stripped = full
            .split_once("<!-- Generated by ")
            .map(|(_, tail)| format!("<!-- Generated by {tail}"))
            .expect("header");
        let stripped = stripped.replace(
            " xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
            "",
        );
        assert_eq!(stripped, inline, "{src}");
    }
}
