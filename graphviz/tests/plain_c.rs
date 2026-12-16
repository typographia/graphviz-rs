//! The plain renderer (`-Tplain`, `write_plain`, `lib/common/output.c`) plus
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
fn oracle() -> Option<PathBuf> {
    let path = under_cross_validate(&["ref-root", "bin", "dot"]);
    if path.is_none() {
        eprintln!("skipping oracle check: cross-validate/ref-root/bin/dot not found");
    }
    path
}
fn corpus_files() -> Option<Vec<PathBuf>> {
    let root = under_cross_validate(&[])?;
    let list = std::fs::read_to_string(under_cross_validate(&["corpus.list"])?).ok()?;
    let mut ordered = Vec::new();
    for name in list.split('\n') {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let rel = name.strip_prefix("corpus/").unwrap_or(name);
        let path = root.join("corpus").join(rel);
        if path.exists() {
            ordered.push(path);
        }
    }
    Some(ordered)
}
fn plain_goldens() -> Option<Vec<(PathBuf, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(under_cross_validate(&["golden", "plain"])?)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for entry in entries {
        let name = entry
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let Some(base) = name.strip_suffix(".gv.plain") else {
            continue;
        };
        let corpus = under_cross_validate(&["corpus", "custom"])
            .map(|d| d.join(format!("{base}.gv")))
            .filter(|p| p.exists())?;
        let bytes = std::fs::read(entry).ok()?;
        out.push((corpus, bytes));
    }
    Some(out)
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
#[test]
fn plain_matches_the_goldens() {
    let Some(goldens) = plain_goldens() else {
        eprintln!("skipping: cross-validate/golden/plain not found");
        return;
    };
    assert_eq!(
        goldens.len(),
        15,
        "expected the 15 pos-carrying goldens (W5 added two pos-bearing seeds)"
    );
    for (corpus, golden) in goldens {
        let bytes = std::fs::read(&corpus).expect("read corpus file");
        let mine = run_dot(&["-Knop1", "-Tplain"], &bytes);
        assert_eq!(code(&mine), 0, "-Knop1 -Tplain {}", corpus.display());
        assert_eq!(
            String::from_utf8_lossy(&mine.stdout),
            String::from_utf8_lossy(&golden),
            "-Knop1 -Tplain {}",
            corpus.display()
        );
    }
}
#[test]
fn plain_matches_the_reference_on_the_corpus() {
    let Some(dot) = oracle() else { return };
    let Some(files) = corpus_files() else { return };
    let mut failures = 0;
    for path in &files {
        let bytes = std::fs::read(path).expect("read corpus file");
        if bytes
            .windows(14)
            .any(|w| w.eq_ignore_ascii_case(b"charset=latin1"))
        {
            eprintln!("skipping (charset=latin1 boundary): {}", path.display());
            continue;
        }
        let mine = run_dot(&["-Knop1", "-Tplain"], &bytes);
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], &bytes);
        let ours_err = String::from_utf8_lossy(&mine.stderr);
        let their_err = String::from_utf8_lossy(&theirs.stderr);
        if mine.stdout != theirs.stdout
            || mine.status.code() != theirs.status.code()
            || error_lines(&ours_err) != error_lines(&their_err)
        {
            failures += 1;
            eprintln!(
                "MISMATCH -Knop1 -Tplain {}: status {:?} vs {:?}, stdout {} vs {} bytes\n  our stderr {:?}\n  ref stderr {:?}\n  our stdout:\n{}\n  ref stdout:\n{}",
                path.display(),
                mine.status.code(),
                theirs.status.code(),
                mine.stdout.len(),
                theirs.stdout.len(),
                ours_err,
                their_err,
                String::from_utf8_lossy(&mine.stdout),
                String::from_utf8_lossy(&theirs.stdout),
            );
        }
    }
    assert_eq!(failures, 0, "{failures} corpus files mismatch the oracle");
}
#[test]
fn plain_failure_path_matches_the_reference() {
    let Some(dot) = oracle() else { return };
    for graph in [
        &b"digraph { a [pos=\"1,2\"]; b; a->b [label=\"xy\"] }"[..],
        b"digraph { a; b [shape=box, label=\"hello world\"]; a->b [label=\"xy\"] }",
        b"digraph { a [pos=\"1,2\", shape=record, label=\"{<a> x|<b> y}\"]; b }",
        b"digraph { a [pos=\"1,2\"]; b [shape=plaintext, label=<<B>HTML</B><BR/>label>] }",
        b"graph { a [pos=\"1,2\"]; b; a -- b }",
    ] {
        let mine = run_dot(&["-Knop1", "-Tplain"], graph);
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], graph);
        assert_eq!(code(&theirs), 1, "reference exits 1 for {:?}", graph);
        assert_eq!(code(&mine), 1, "we exit 1 for {:?}", graph);
        assert_eq!(
            String::from_utf8_lossy(&mine.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "plain stdout for {:?}",
            graph
        );
        assert_eq!(
            error_lines(&String::from_utf8_lossy(&mine.stderr)),
            error_lines(&String::from_utf8_lossy(&theirs.stderr)),
            "stderr for {:?}",
            graph
        );
    }
}
#[test]
fn plain_xlabel_order_corpus_pin() {
    let Some(goldens) = plain_goldens() else {
        eprintln!("skipping: cross-validate/golden/plain not found");
        return;
    };
    let Some((corpus, golden)) = goldens.into_iter().find(|(c, _)| {
        c.file_name()
            .is_some_and(|n| n.to_str() == Some("custom-pos-xlabel-order.gv"))
    }) else {
        panic!("custom-pos-xlabel-order.gv must stay in the corpus with a plain golden");
    };
    let bytes = std::fs::read(&corpus).expect("read corpus file");
    let mine = run_dot(&["-Knop1", "-Tplain"], &bytes);
    assert_eq!(
        String::from_utf8_lossy(&mine.stdout),
        String::from_utf8_lossy(&golden),
        "xlabel candidate scan order regressed"
    );
}
#[test]
fn plain_renders_each_graph_of_a_stream() {
    let Some(dot) = oracle() else { return };
    let input = b"digraph { a [pos=\"0,0\"]; b [pos=\"72,72\"]; a -> b }\n\
                  digraph { c [pos=\"10,10\"] }\n";
    let mine = run_dot(&["-Knop1", "-Tplain"], input);
    let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], input);
    assert_eq!(code(&mine), code(&theirs));
    assert_eq!(
        String::from_utf8_lossy(&mine.stdout),
        String::from_utf8_lossy(&theirs.stdout)
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn size_scaling_is_a_boundary_but_a_fitting_size_renders() {
    let body = "a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -> b";
    for size in ["\"1,1\"", "\"100,100\""] {
        let source = format!("digraph{{size={size}; {body}}}");
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "size={size}");
        let Some(dot) = oracle() else {
            panic!("oracle-required pin: build cross-validate/ref-root (RULEBOOK \u{a7}7.6)")
        };
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "size={size}"
        );
    }
    let failing = b"digraph{size=\"1,1\"; a; b [pos=\"100,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tplain"], failing);
    assert_eq!(code(&ours), 1);
    let Some(dot) = oracle() else {
        panic!("oracle-required pin: build cross-validate/ref-root (RULEBOOK \u{a7}7.6)")
    };
    let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], failing);
    assert_eq!(code(&theirs), 1);
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout),
        "degenerate size fixture"
    );
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        String::from_utf8_lossy(&theirs.stderr),
        "degenerate size stderr"
    );
}
#[test]
fn entity_labels_match_the_reference_in_plain() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\" label=\"A&#;B&copy;C\"] b [pos=\"200,0\"] a -> b}",
        "digraph{a [pos=\"0,0\" label=\"p&thetasym;q&theta;r&mdash;&nbsp;&not;\"] b [pos=\"200,0\"] a -> b}",
        "digraph{a [pos=\"0,0\" label=\"q&#38;w&#x263A;\"] b [pos=\"200,0\"] a -> b}",
    ] {
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
    }
}
#[test]
fn self_arc_ports_and_viewport_zoom_match_the_reference() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=n, headport=w]}",
        "digraph{a [pos=\"0,0\"]; a -> a [tailport=n, headport=s, label=\"cccc\"]}",
        "digraph{viewport=\"1,1,0.5\"; a [pos=\"0,0\"]; b [pos=\"120,0\"]; a -> b}",
        "digraph{viewport=\"262\"; a [pos=\"0,0\"]; b [pos=\"200,0\"]; a -> b [tailport=n]; a -> b}",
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
#[test]
fn record_compass_ports_match_the_reference_in_plain() {
    let Some(dot) = oracle() else { return };
    let record = r#"shape=record, label="{<f>p|<g>q}""#;
    let cases = [
        ("n", "n", true),
        ("ne", "sw", true),
        ("s", "_", true),
        ("_", "ne", true),
        ("zz", "zz", true),
        ("zz", "f", true),
        ("_x", "n", true),
    ];
    for (tail, head, check_stderr) in cases {
        let source = format!(
            "digraph{{a [pos=\"0,0\", {record}]; b [pos=\"200,0\", {record}]; a -> b [tailport={tail}, headport={head}, label=\"x\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
        if check_stderr {
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "stderr: {source}"
            );
        }
    }
    for (tail, head) in [("n", "n"), ("ne", "ne"), ("_", "s"), ("zz", "zz")] {
        let source = format!(
            "digraph{{a [pos=\"0,0\", {record}]; a -> a [tailport={tail}, headport={head}]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "stderr: {source}"
        );
    }
}
#[test]
fn record_north_ports_anchor_at_the_record_top() {
    let Some(dot) = oracle() else { return };
    let source = "digraph{a [pos=\"0,0\", shape=record, label=\"{<f>p|<g>q}\"]; b [pos=\"200,0\", shape=record, label=\"{<f>p|<g>q}\"]; a -> b [tailport=n, headport=n, label=\"x\"]}";
    let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
    assert_eq!(code(&ours), 0);
    let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout),
        "{source}"
    );
    let doc = String::from_utf8_lossy(&ours.stdout);
    assert!(doc.starts_with("graph 1 3.5278 0.92917\n"), "{doc}");
    assert!(
        doc.contains("edge a b 4 0.375 0.69583 0.375 0.69583"),
        "{doc}"
    );
}
#[test]
fn chk_port_colon_split_matches_the_reference_in_plain() {
    let Some(dot) = oracle() else { return };
    let record = r#"shape=record, label="{<f>p|<g>q}""#;
    let poly_cases = [
        ("n:e", "n:e"),
        (":e", ":e"),
        ("nx:e", "nx:e"),
        ("n:", "n:"),
        (":", ":"),
        ("n:e:x", "n:e:x"),
        ("ne:", "ne:"),
    ];
    for (tail, head) in poly_cases {
        let source = format!(
            "digraph{{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"{tail}\", headport=\"{head}\", label=\"\\E\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "stderr: {source}"
        );
    }
    let record_cases = [("f:n", "g:s"), ("zz:n", "zz:n"), ("zz:", "zz:")];
    for (tail, head) in record_cases {
        let source = format!(
            "digraph{{a [pos=\"0,0\", {record}]; b [pos=\"100,0\", {record}]; a -> b [tailport=\"{tail}\", headport=\"{head}\"]}}"
        );
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "stderr: {source}"
        );
    }
}
#[test]
fn self_right_pair_y_equality_flips_sgn_in_plain() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph{a [pos=\"0,0\", shape=box, width=1, height=0.5]; a -> a [tailport=ne, headport=n]}",
        "digraph{a [pos=\"0,0\", shape=box, width=1, height=0.5]; a -> a [tailport=s, headport=se]}",
        "digraph{a [pos=\"0,0\", shape=rectangle]; a -> a [tailport=ne, headport=n]}",
    ] {
        for engine in ["-Knop1", "-Knop2"] {
            let ours = run_dot(&[engine, "-Tplain"], source.as_bytes());
            assert_eq!(code(&ours), 0, "{engine} {source}");
            let theirs = run_ref(&dot, &[engine, "-Tplain"], source.as_bytes());
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{engine} {source}"
            );
        }
    }
}
#[test]
fn label_escapes_match_the_reference_in_plain() {
    let Some(dot) = oracle() else { return };
    let cases = [
        (
            "digraph{a [pos=\"0,0\", label=\"x\\Ty\"]; b [pos=\"100,0\"]}",
            "node a 0.375 0.25 0.75 0.5 \"x\\Ty\" solid ellipse black lightgrey",
        ),
        (
            "digraph{a [pos=\"0,0\", label=\"a\\\\b\"]; b [pos=\"100,0\"]}",
            "node a 0.375 0.25 0.75 0.5 \"a\\\\b\" solid ellipse black lightgrey",
        ),
        (
            "digraph{a [pos=\"0,0\", label=\"x\\Gy\"]; b [pos=\"100,0\"]}",
            "node a 0.4662 0.25 0.9324 0.5 \"x%1y\" solid ellipse black lightgrey",
        ),
        (
            "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [label=\"x\\Ny\"]}",
            "edge a b 4 0.75452 0.25 0.89997 0.25 1.0688 0.25 1.2263 0.25 \"x\\Ny\" 1.1578 0.36667 solid black",
        ),
        (
            "digraph{a [pos=\"0,0\", shape=record, label=\"x\\Ty\"]}",
            "node a 0.375 0.25694 0.75 0.51389 \"x\\Ty\" solid record black lightgrey",
        ),
    ];
    for (source, expected_line) in cases {
        let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&ours), 0, "{source}");
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
        assert_eq!(code(&theirs), 0, "{source}");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{source}"
        );
        let doc = String::from_utf8_lossy(&ours.stdout);
        assert!(
            doc.lines().any(|l| l == expected_line),
            "missing line {expected_line:?} in\n{doc}"
        );
    }
}
#[test]
fn record_bad_compass_warns_in_plain() {
    let Some(dot) = oracle() else { return };
    let record = r#"shape=record, label="{<f>p|<g>q}""#;
    let source = format!(
        "digraph{{a [pos=\"0,0\", {record}]; b [pos=\"100,0\", {record}]; a -> b [tailport=\"f:zz\", headport=\"g:q\"]}}"
    );
    let ours = run_dot(&["-Knop1", "-Tplain"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], source.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        "Warning: node a, port f, unrecognized compass point 'zz' - ignored\n\
         Warning: node b, port g, unrecognized compass point 'q' - ignored\n",
        "{source}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr)
    );
    assert_eq!(ours.stdout, theirs.stdout, "{source}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn the_size_fit_reads_the_padded_job_box() {
    let Some(dot) = oracle() else { return };
    for source in [
        "digraph G { size=\"1,1\"; a -> b }\n",
        "digraph G { pad=0.5; margin=\"0,0\"; size=\"1,1\"; a -> b }\n",
        "digraph G { pad=1; size=\"2,2\"; a -> b }\n",
        "digraph G { pad=\"0.2,0.4\"; size=\"1,2\"; a -> b }\n",
        "digraph G { pad=0.3; a -> b }\n",
    ] {
        for args in [["-Tplain"], ["-Tdot"], ["-Tsvg"], ["-Tcanon"], ["-Tcmapx"]] {
            let ours = run_dot(&args, source.as_bytes());
            let theirs = run_ref(&dot, &args, source.as_bytes());
            assert_eq!(code(&ours), code(&theirs), "{args:?} {source}");
            assert_eq!(
                String::from_utf8_lossy(&ours.stdout),
                String::from_utf8_lossy(&theirs.stdout),
                "{args:?} {source}"
            );
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{args:?} {source}"
            );
        }
    }
}
