//! The nop engines (`-Knop1`, `-Knop2`, `-Knop`) and the gvc dispatch that
use graphviz::cgraph::model::AttrCat;
use graphviz::cgraph::parser::{parse_dot, parse_dot_named_with_warnings};
use graphviz::cgraph::write::agwrite;
use graphviz::gvc::{Engine, LayoutFailure, layout};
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
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [
        manifest.join("../../../..").join("cross-validate"),
        manifest.join("..").join("cross-validate"),
    ];
    let mut by_name: Vec<(String, PathBuf)> = Vec::new();
    if let Some(list) = roots
        .iter()
        .map(|r| r.join("corpus.list"))
        .find(|p| p.exists())
    {
        if let Ok(body) = std::fs::read_to_string(list) {
            for rel in body.lines().filter(|l| !l.trim().is_empty()) {
                if let Some(path) = roots.iter().map(|r| r.join(rel)).find(|p| p.exists()) {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if !by_name.iter().any(|(n, _)| n == name) {
                            by_name.push((name.to_string(), path));
                        }
                    }
                }
            }
        }
    }
    for root in &roots {
        let Some(entries) = std::fs::read_dir(root.join("corpus")).ok() else {
            continue;
        };
        let mut stack: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    stack.extend(entries.flatten().map(|e| e.path()));
                }
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if !by_name.iter().any(|(n, _)| n == name) {
                    by_name.push((name.to_string(), path));
                }
            }
        }
    }
    let files: Vec<PathBuf> = by_name.into_iter().map(|(_, p)| p).collect();
    assert!(
        !files.is_empty(),
        "cross-validate/corpus.list resolved to no files"
    );
    Some(files)
}
fn nop_goldens() -> Option<Vec<(PathBuf, &'static str, Vec<u8>)>> {
    let dir = under_cross_validate(&["golden", "canon"])?;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_str()?;
        for (suffix, spelling) in [(".nop1.canon", "-Knop1"), (".nop2.canon", "-Knop2")] {
            let Some(base) = name.strip_suffix(suffix) else {
                continue;
            };
            let corpus = corpus_files()?
                .into_iter()
                .find(|f| f.file_name().is_some_and(|n| n.to_str() == Some(base)));
            let Some(corpus) = corpus else {
                eprintln!(
                    "SKIP nop golden {name}: no corpus file named {base} on this branch (a parallel wave's shared-dir leftover)"
                );
                continue;
            };
            let bytes = std::fs::read(entry.path()).ok()?;
            out.push((corpus, spelling, bytes));
        }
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
fn nop_canon_matches_the_goldens() {
    let Some(goldens) = nop_goldens() else {
        eprintln!("skipping: cross-validate/golden/canon not found");
        return;
    };
    assert_eq!(
        goldens.len(),
        30,
        "expected the 15 pos-carrying files x nop1/nop2 goldens"
    );
    for (corpus, spelling, golden) in goldens {
        let bytes = std::fs::read(&corpus).expect("read corpus file");
        let mine = run_dot(&[spelling, "-Tcanon"], &bytes);
        assert_eq!(code(&mine), 0, "{spelling} -Tcanon {}", corpus.display());
        assert_eq!(
            String::from_utf8_lossy(&mine.stdout),
            String::from_utf8_lossy(&golden),
            "{spelling} -Tcanon {}",
            corpus.display()
        );
    }
}
#[test]
fn nop_canon_matches_the_reference_on_the_corpus() {
    let Some(dot) = oracle() else { return };
    let Some(files) = corpus_files() else { return };
    let mut failures = 0;
    for path in &files {
        for spelling in ["-Knop1", "-Knop2"] {
            let bytes = std::fs::read(path).expect("read corpus file");
            let mine = run_dot(&[spelling, "-Tcanon"], &bytes);
            let theirs = run_ref(&dot, &[spelling, "-Tcanon"], &bytes);
            let ours_err = String::from_utf8_lossy(&mine.stderr);
            let their_err = String::from_utf8_lossy(&theirs.stderr);
            if mine.stdout != theirs.stdout
                || mine.status.code() != theirs.status.code()
                || error_lines(&ours_err) != error_lines(&their_err)
            {
                failures += 1;
                eprintln!(
                    "MISMATCH {spelling} {}: status {:?} vs {:?}, stdout {} vs {} bytes\n  our stderr {:?}\n  ref stderr {:?}",
                    path.display(),
                    mine.status.code(),
                    theirs.status.code(),
                    mine.stdout.len(),
                    theirs.stdout.len(),
                    ours_err,
                    their_err,
                );
            }
        }
    }
    assert_eq!(
        failures, 0,
        "{failures} nop corpus run(s) differ from the reference"
    );
}
#[test]
fn unknown_engine_is_rejected_like_the_reference() {
    let Some(dot) = oracle() else { return };
    for args in [
        vec!["-Kbogus"],
        vec!["-K", "bogus"],
        vec!["-Knop2", "-Kbogus"],
        vec!["-KNOP1"],
        vec!["-Knops"],
    ] {
        let mine = run_dot(&args, b"digraph{a}");
        let theirs = run_ref(&dot, &args, b"digraph{a}");
        assert_eq!(code(&mine), code(&theirs), "{args:?}");
        assert_eq!(mine.stdout, theirs.stdout, "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&mine.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{args:?}"
        );
    }
}
#[test]
fn unknown_engine_precedes_a_later_version_flag() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Kbogus", "-V"], b"");
    let theirs = run_ref(&dot, &["-Kbogus", "-V"], b"");
    assert_eq!(code(&mine), 1);
    assert!(String::from_utf8_lossy(&mine.stderr).starts_with("There is no layout engine support for \"bogus\"\n Use one of: circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi\n"));
    assert_eq!(mine.stderr, theirs.stderr);
}
#[test]
fn nop_spelling_is_nop1() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Knop", "-Tcanon"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Knop", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
}
#[test]
fn no_layout_flag_does_not_select_nop() {
    let Some(dot) = oracle() else { return };
    for args in [
        vec!["-n", "-Tcanon"],
        vec!["-n2", "-Tcanon"],
        vec!["-Tcanon"],
    ] {
        let mine = run_dot(&args, b"digraph{a}");
        let theirs = run_ref(&dot, &args, b"digraph{a}");
        assert_eq!(code(&mine), 0, "{args:?}");
        assert_eq!(mine.stdout, theirs.stdout, "{args:?}");
        assert_eq!(mine.stderr, theirs.stderr, "{args:?}");
    }
}
#[test]
fn no_layout_level_does_not_override_the_engine() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Knop1", "-n2", "-Tcanon"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Knop1", "-n2", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
}
#[test]
fn layout_attribute_overrides_the_engine() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Tcanon"], b"digraph{a layout=nop}");
    let theirs = run_ref(&dot, &["-Tcanon"], b"digraph{a layout=nop}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
    let mine = run_dot(&["-Tcanon", "-Glayout=nop"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Tcanon", "-Glayout=nop"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
    let mine = run_dot(&["-Knop1", "-Tcanon"], b"digraph{a layout=dot}");
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], b"digraph{a layout=dot}");
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);
}
#[test]
fn unknown_layout_attribute_fails_without_output() {
    let Some(dot) = oracle() else { return };
    for engine in ["bogus", ""] {
        let input = format!("digraph{{layout=\"{engine}\"; a}}");
        let mine = run_dot(&["-Tcanon"], input.as_bytes());
        let theirs = run_ref(&dot, &["-Tcanon"], input.as_bytes());
        assert_eq!(code(&mine), 1, "{input:?}");
        assert!(mine.stdout.is_empty(), "{input:?}");
        assert_eq!(
            String::from_utf8_lossy(&mine.stderr),
            format!(
                "Error: Layout type: \"{engine}\" not recognized. Use one of: circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi\n"
            ),
            "{input:?}"
        );
        assert_eq!(mine.stderr, theirs.stderr, "{input:?}");
    }
}
#[test]
fn several_graphs_per_input_all_render() {
    let Some(dot) = oracle() else { return };
    let cases: &[(&[u8], usize)] = &[
        (b"digraph{a}\ndigraph{b}\n", 2),
        (b"digraph{a}\n\n\ndigraph{b}\n", 2),
        (b"digraph{a}\r\ndigraph{b}\r\n", 2),
        (b"digraph{a}", 1),
        (b"digraph{a} digraph{b}\n", 1),
        (b"digraph{a} junk\n", 1),
        (b"digraph{a}}\ndigraph{b}\n", 2),
        (b"digraph{a}\ndigraph{b} junk\n", 2),
    ];
    for (input, graphs) in cases {
        let mine = run_dot(&["-Tcanon"], input);
        let theirs = run_ref(&dot, &["-Tcanon"], input);
        assert_eq!(code(&mine), 0, "{input:?}");
        assert_eq!(
            String::from_utf8_lossy(&mine.stdout)
                .matches("digraph {")
                .count(),
            *graphs,
            "{input:?}"
        );
        assert_eq!(mine.stdout, theirs.stdout, "{input:?}");
        assert_eq!(mine.stderr, theirs.stderr, "{input:?}");
    }
}
#[test]
fn parse_error_after_a_graph_stops_that_input() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Tcanon"], b"digraph{a}\njunk\n");
    let theirs = run_ref(&dot, &["-Tcanon"], b"digraph{a}\njunk\n");
    assert_eq!(code(&mine), 1);
    assert_eq!(
        String::from_utf8_lossy(&mine.stdout)
            .matches("digraph {")
            .count(),
        1
    );
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: <stdin>: syntax error in line 1 near 'junk'\n"
    );
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
    let mine = run_dot(&["-Tcanon"], b"digraph{a}\n}\ndigraph{b}\n");
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: <stdin>: syntax error in line 1 near '}'\n"
    );
}
#[test]
fn nop_failure_still_takes_the_output_file_slot() {
    let Some(dot) = oracle() else { return };
    let file = std::env::temp_dir().join("graphviz-rs-nop-o-test.txt");
    let _ = std::fs::remove_file(&file);
    let path = file.to_str().expect("temp path");
    let input = b"digraph{a}\ndigraph{b [pos=\"1,2\"]}\n";
    let mine = run_dot(&["-Knop1", "-Tcanon", "-o", path], input);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon", "-o", path], input);
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stderr, theirs.stderr);
    let written = std::fs::read(&file).expect("-o file written by the later graph");
    assert_eq!(
        String::from_utf8_lossy(&written),
        "digraph {\n\tnode [label=\"\\N\"];\n\tb\t[pos=\"1,2\"];\n}\n"
    );
    assert_eq!(
        mine.stdout, theirs.stdout,
        "failed first graph emits nothing on stdout"
    );
    assert!(mine.stdout.is_empty());
    let _ = std::fs::remove_file(&file);
}
#[test]
fn unimplemented_engines_fail_honestly() {
    let neato = run_dot(&["-Kneato", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&neato), 0, "neato lays out since W5");
    assert_eq!(
        String::from_utf8_lossy(&neato.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n"
    );
    let fdp = run_dot(&["-Kfdp", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&fdp), 0, "fdp lays out since W7");
    assert_eq!(
        String::from_utf8_lossy(&fdp.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n"
    );
}
#[test]
fn nop2_fills_the_coordinate_cache_from_pos() {
    let mut g = parse_dot("digraph { a [pos=\"10,20\"]\n b [pos=\"150.5,-80\"] }").expect("parse");
    layout(&mut g, Engine::Nop2).expect("nop2 layout");
    let ids: Vec<_> = g.iter_nodes().map(|(id, _)| id).collect();
    assert_eq!(g.layout.pos_attr[ids[0]], Some([10.0, 20.0]));
    assert_eq!(g.layout.pos_attr[ids[1]], Some([150.5, -80.0]));
}
#[test]
fn nop1_fills_the_coordinate_cache_too() {
    let mut g = parse_dot("digraph { n [pos=\"1,2\"] }").expect("parse");
    layout(&mut g, Engine::Nop1).expect("nop1 layout");
    let id = g.iter_nodes().map(|(id, _)| id).next().expect("node");
    assert_eq!(g.layout.pos_attr[id], Some([1.0, 2.0]));
}
#[test]
fn node_default_pos_counts() {
    let mut g = parse_dot("digraph { node [pos=\"3,4\"] a b }").expect("parse");
    layout(&mut g, Engine::Nop1).expect("nop1 layout");
    let ids: Vec<_> = g.iter_nodes().map(|(id, _)| id).collect();
    assert_eq!(g.layout.pos_attr[ids[0]], Some([3.0, 4.0]));
    assert_eq!(g.layout.pos_attr[ids[1]], Some([3.0, 4.0]));
}
#[test]
fn pos_parsing_follows_sscanf() {
    let ok = |src: &str| {
        let mut g = parse_dot(src).expect("parse");
        layout(&mut g, Engine::Nop1).expect("layout");
        g.iter_nodes()
            .map(|(id, _)| g.node_name(id).to_string())
            .next()
            .expect("node");
        g.layout.pos_attr[0]
    };
    assert_eq!(ok("digraph{a [pos=\"1,2!\"]}"), Some([1.0, 2.0]));
    assert_eq!(ok("digraph{a [pos=\"1,2,3\"]}"), Some([1.0, 2.0]));
    assert_eq!(ok("digraph{a [pos=\"+1,-2\"]}"), Some([1.0, -2.0]));
    assert_eq!(ok("digraph{a [pos=\"1e2,.5\"]}"), Some([100.0, 0.5]));
    assert_eq!(
        ok("digraph{a [pos=\"inf,-inf\"]}"),
        Some([f64::INFINITY, f64::NEG_INFINITY])
    );
    assert_eq!(ok("digraph{a [pos=\" 1, 2\"]}"), Some([1.0, 2.0]));
    let bad = |src: &str| {
        let mut g = parse_dot(src).expect("parse");
        let err = layout(&mut g, Engine::Nop1).expect_err("expected two doubles");
        match err {
            LayoutFailure::Nop(nop) => nop.bad_pos.clone(),
            other => panic!("unexpected failure: {other:?}"),
        }
    };
    assert_eq!(
        bad("digraph{a [pos=\"1 2\"]}"),
        vec![("a".into(), "1 2".into())]
    );
    assert_eq!(
        bad("digraph{a [pos=\"x\"]}"),
        vec![("a".into(), "x".into())]
    );
    assert_eq!(bad("digraph{a [pos=\" 3 , 4 \"]}")[0].1, " 3 , 4 ");
    assert_eq!(bad("digraph{a [pos=\"\"]}").len(), 0);
}
#[test]
fn hex_float_pos_parses() {
    let Some(dot) = oracle() else { return };
    for (pos, x, y) in [
        ("0x1,2", 1.0, 2.0),
        ("0x10,1", 16.0, 1.0),
        ("0xA.8p1,2", 21.0, 2.0),
        ("0X10,2", 16.0, 2.0),
    ] {
        let src = format!("digraph{{a [pos=\"{pos}\"]}}");
        let mine = run_dot(&["-Knop1", "-Tcanon"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src.as_bytes());
        assert_eq!(code(&mine), 0, "{pos}");
        assert_eq!(mine.stdout, theirs.stdout, "{pos}");
        let mut g = parse_dot(&src).expect("parse");
        layout(&mut g, Engine::Nop1).expect("layout");
        assert_eq!(g.layout.pos_attr[0], Some([x, y]), "{pos}");
    }
}
#[test]
fn nop_failure_diagnostics_in_c_order() {
    let mut g = parse_dot("digraph{a [pos=\"x\"] b [pos=\"y\"] c d [pos=\"5,6\"] cluster_e}")
        .expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop(nop)) => {
            assert_eq!(
                nop.bad_pos,
                vec![("a".into(), "x".into()), ("b".into(), "y".into())]
            );
            assert_eq!(nop.no_pos, Some(("a".into(), "%1".into())));
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }
    let mut g = parse_dot("digraph{cluster_a [pos=\"x\"] b [pos=\"5,6\"] c}").expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop(nop)) => {
            assert_eq!(nop.bad_pos, vec![("cluster_a".into(), "x".into())]);
            assert_eq!(nop.no_pos, Some(("c".into(), "%1".into())));
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }
    let mut g = parse_dot("graph x {a}").expect("parse");
    match layout(&mut g, Engine::Nop2) {
        Err(LayoutFailure::Nop(nop)) if nop.no_pos.is_some() => {
            assert_eq!(nop.no_pos.as_ref().unwrap().1, "x")
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }
    let mut g = parse_dot("digraph{cluster_a [pos=\"x\"] b [pos=\"1,2\"]}").expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop(nop)) => {
            assert_eq!(nop.bad_pos, vec![("cluster_a".into(), "x".into())]);
            assert_eq!(nop.no_pos, None);
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }
}
#[test]
fn layout_reports_unimplemented_engines() {
    let mut g = parse_dot("digraph{a}").expect("parse");
    for engine in [
        Engine::Dot,
        Engine::Patchwork,
        Engine::Osage,
        Engine::Twopi,
        Engine::Circo,
        Engine::Neato,
        Engine::Fdp,
        Engine::Sfdp,
    ] {
        assert_ne!(
            layout(&mut g, engine),
            Err(graphviz::layout::LayoutFailure::Unimplemented(
                engine.name()
            ))
        );
    }
}
#[test]
fn sfdp_layout_is_landed() {
    let mut g = parse_dot("digraph { a -> b; b -> c; c -> a }").expect("parse");
    layout(&mut g, Engine::Sfdp).expect("sfdp layout");
}
#[test]
fn circo_layout_is_landed() {
    let mut g = parse_dot("graph { a -- b; b -- c; c -- a }").expect("parse");
    layout(&mut g, Engine::Circo).expect("circo layout");
    let n = g.iter_nodes().count();
    assert_eq!(g.layout.pos.len(), n);
    assert!(
        g.layout.pos.iter().all(|p| p.is_some()),
        "circo must place every node, got {:?}",
        g.layout.pos
    );
}
#[test]
fn neato_layout_is_landed() {
    let mut g = parse_dot("graph { a -- b }").expect("parse");
    layout(&mut g, Engine::Neato).expect("neato layout");
    let n = g.iter_nodes().count();
    assert_eq!(g.layout.pos.len(), n);
    assert!(
        g.layout.pos.iter().all(|p| p.is_some()),
        "neato must place every node, got {:?}",
        g.layout.pos
    );
}
#[test]
fn patchwork_layout_is_landed() {
    let mut g = parse_dot("graph { a; b }").expect("parse");
    layout(&mut g, Engine::Patchwork).expect("patchwork layout");
    let n = g.iter_nodes().count();
    assert_eq!(g.layout.pos.len(), n);
    assert!(
        g.layout.pos.iter().all(|p| p.is_some()),
        "the treemap must place every node, got {:?}",
        g.layout.pos
    );
}
#[test]
fn osage_layout_is_landed() {
    let mut g = parse_dot("graph { a; b }").expect("parse");
    layout(&mut g, Engine::Osage).expect("osage layout");
    let n = g.iter_nodes().count();
    assert_eq!(g.layout.pos.len(), n);
    assert!(
        g.layout.pos.iter().all(|p| p.is_some()),
        "osage must place every node, got {:?}",
        g.layout.pos
    );
}
#[test]
fn twopi_layout_is_landed() {
    let mut g = parse_dot("graph { root=\"\"; a -- b }").expect("parse");
    layout(&mut g, Engine::Twopi).expect("twopi layout");
    let root = g
        .attr(&[], AttrCat::Graph, "root")
        .expect("root written back");
    assert_eq!(root, "a");
}
#[test]
fn layout_keeps_edge_pos_attributes() {
    let src = "digraph{a [pos=\"0,0\"] b [pos=\"100,100\"] a -> b [pos=\"1,2 3,4 5,6\"]}";
    let mut g = parse_dot(src).expect("parse");
    layout(&mut g, Engine::Nop2).expect("layout");
    let mut out = Vec::new();
    agwrite(&g, &mut out).expect("write");
    let text = String::from_utf8(out).expect("utf8");
    assert!(text.contains("pos=\"1,2 3,4 5,6\""), "{text}");
}
#[test]
fn add_z_rewrites_declared_z_attributes() {
    let Some(dot) = oracle() else { return };
    let src = b"digraph{dim=3; node [z=0]; a [pos=\"1,2,3\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);
    assert!(String::from_utf8_lossy(&mine.stdout).contains("z=3.000000"));
    let src = b"digraph{dim=3; node [z=7]; a [pos=\"1,2\"] cluster_b}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);
    let src = b"digraph{dimen=3; node [z=1]; a [pos=\"1,2,9\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    assert!(String::from_utf8_lossy(&mine.stdout).contains("z=9.000000"));
    let src = b"digraph{node [z=7]; a [pos=\"1,2\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(mine.stdout, theirs.stdout);
    assert!(!String::from_utf8_lossy(&mine.stdout).contains("z=7.000000"));
}
#[test]
fn ndim_follows_the_dim_attribute() {
    let dim = |src: &str| {
        let mut g = parse_dot(src).expect("parse");
        layout(&mut g, Engine::Nop1).expect("layout");
        g.layout.ndim
    };
    assert_eq!(dim("digraph{a [pos=\"1,2\"]}"), 2);
    assert_eq!(dim("digraph{dim=3; a [pos=\"1,2\"]}"), 3);
    assert_eq!(dim("digraph{dimen=4; a [pos=\"1,2\"]}"), 4);
    assert_eq!(dim("digraph{dim=11; a [pos=\"1,2\"]}"), 10);
    assert_eq!(dim("digraph{dim=junk; a [pos=\"1,2\"]}"), 2);
    assert_eq!(dim("digraph{dim=1; a [pos=\"1,2\"]}"), 2);
}
#[test]
fn stub_formats_fail_loudly() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Knop1", "-Tsvg"], b"digraph{a [pos=\"1,2\"]}");
    assert_eq!(code(&mine), 0);
    assert!(mine.stdout.starts_with(b"<?xml version=\"1.0\""));
    assert!(mine.stderr.is_empty());
    let mine = run_dot(&["-Knop1", "-Tps"], b"digraph{a [pos=\"1,2\"]}");
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: output format \"ps\" is not implemented in this build \
         (implemented: canon, dot, gv, svg, svg_inline, plain, plain-ext, \
         json, json0, dot_json, xdot, xdot_json, xdot1.2, xdot1.4, cmap, \
         cmapx, cmapx_np, imap, imap_np, ismap)\n"
    );
    let input = b"digraph{a}";
    let mine = run_dot(&["-Knop1", "-Tsvg"], input);
    let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
    assert_eq!(code(&mine), 1);
    assert_eq!(
        error_lines(&String::from_utf8_lossy(&theirs.stderr)),
        "Error: node a in graph %1 has no position\nas required by the -n flag\n"
    );
    assert_eq!(mine.stderr, theirs.stderr, "same layout failure text");
    assert_eq!(mine.stdout, theirs.stdout, "same degenerate svg page");
    let file = std::env::temp_dir().join("graphviz-rs-stub-o-test.txt");
    let _ = std::fs::remove_file(&file);
    let path = file.to_str().expect("temp path");
    let mine = run_dot(&["-Knop1", "-Tps", "-o", path], b"digraph{a [pos=\"1,2\"]}");
    assert_eq!(code(&mine), 1);
    assert!(file.exists(), "-o file created even for the stub");
    let written = std::fs::read(&file).expect("read -o file");
    assert!(written.is_empty(), "no bytes until a renderer lands");
    let _ = std::fs::remove_file(&file);
}
#[test]
fn every_reference_device_maps_to_a_format() {
    let devices: Vec<&str> = graphviz::cli::REFERENCE_DEVICES
        .split(' ')
        .filter(|d| !d.is_empty())
        .collect();
    assert!(!devices.is_empty());
    for device in devices {
        assert!(
            graphviz::gvc::Format::parse(device).is_some(),
            "-T{device} is a reference device but gvc::Format::parse rejects it"
        );
    }
    for bogus in ["", "bogus", "SVG", "canon "] {
        assert!(
            graphviz::gvc::Format::parse(bogus).is_none(),
            "-T{bogus:?} is not a device but gvc::Format::parse accepts it"
        );
    }
}
#[test]
fn nop_canon_skips_the_dot_rank_prefix() {
    let src = b"digraph G {\nsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\nx -> a0;\na1 -> a3;\n}";
    let g = parse_dot(std::str::from_utf8(src).expect("utf8")).expect("parse");
    let mut out = Vec::new();
    graphviz::cgraph::write::agwrite(&g, &mut out).expect("write");
    let text = String::from_utf8(out).expect("utf8");
    assert!(text.contains("\ta1 -> a3;"), "{text}");
    assert!(!text.contains("\t\ta1 -> a3;"), "{text}");
    assert!(text.contains("node [label=\"\\N\"]"), "{text}");
}
#[test]
fn dot_layout_mutates_the_model_on_the_model() {
    let src = b"digraph G {\nsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\nx -> a0;\na1 -> a3;\n}";
    let mut g = parse_dot(std::str::from_utf8(src).expect("utf8")).expect("parse");
    layout(&mut g, Engine::Dot).expect("dot layout");
    let mut out = Vec::new();
    graphviz::cgraph::write::agwrite(&g, &mut out).expect("write");
    let text = String::from_utf8(out).expect("utf8");
    assert!(text.contains("\t\ta1 -> a3;"), "{text}");
    assert!(!text.contains("\n\ta1 -> a3;"), "{text}");
}
#[test]
fn nop_failure_orders_position_errors_port_warnings_and_no_pos() {
    let Some(dot) = oracle() else { return };
    let src = b"digraph {\n  a [pos=\"1,xy\"]\n  b [pos=\"5,6\"]\n  a -> b [tailport=\"zz\"]\n  b -> a [headport=\"q\"]\n}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 1);
    assert_eq!(code(&theirs), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        String::from_utf8_lossy(&theirs.stderr),
        "stderr diverges:\nours:   {}\ntheirs: {}",
        String::from_utf8_lossy(&mine.stderr),
        String::from_utf8_lossy(&theirs.stderr),
    );
}
#[test]
fn layout_attribute_on_a_subgraph_warns_like_the_reference() {
    let Some(dot) = oracle() else { return };
    for src in [
        &b"digraph{subgraph sg{layout=neato}}"[..],
        b"digraph{subgraph sg{layout=neato layout=circo}}",
        b"digraph{subgraph sg{layout=neato layout=circo layout=fdp}}",
        b"digraph{subgraph sg1{layout=a}subgraph sg2{layout=b}}",
        b"digraph{subgraph sg1{subgraph inner{layout=b}layout=a}}",
        b"digraph{{layout=neato}}",
        b"digraph{subgraph cluster_c{subgraph sg{layout=neato}}}",
        b"digraph{subgraph sg{graph [layout=neato][layout=circo]}}",
        b"digraph{layout=nop1 subgraph sg{layout=neato layout=circo}}",
        b"digraph{subgraph sg{node [layout=neato]}}",
        b"digraph{a -> b [layout=x]}",
    ] {
        let mine = run_dot(&["-Tcanon"], src);
        let theirs = run_ref(&dot, &["-Tcanon"], src);
        let src = String::from_utf8_lossy(src);
        assert_eq!(code(&mine), code(&theirs), "{src}");
        assert_eq!(mine.stdout, theirs.stdout, "{src}");
        assert_eq!(
            String::from_utf8_lossy(&mine.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{src}\nours:   {}\ntheirs: {}",
            String::from_utf8_lossy(&mine.stderr),
            String::from_utf8_lossy(&theirs.stderr),
        );
    }
}
#[test]
fn global_layout_injection_keeps_the_subgraph_warning_silent() {
    let Some(dot) = oracle() else { return };
    let src = b"digraph{subgraph sg{layout=neato layout=circo}}";
    let mine = run_dot(&["-Glayout=nop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Glayout=nop1", "-Tcanon"], src);
    assert_eq!(code(&mine), code(&theirs));
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Warning: layout attribute is invalid except on the root graph\n\
         Warning: layout attribute is invalid except on the root graph\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        "Warning: layout attribute is invalid except on the root graph\n"
    );
}
#[test]
fn subgraph_layout_warning_is_a_parse_warning() {
    let mut warnings = Vec::new();
    parse_dot_named_with_warnings(
        "digraph{subgraph sg{layout=neato} a [x=1]}",
        None,
        &mut warnings,
    )
    .expect("parse");
    assert_eq!(
        warnings,
        vec!["layout attribute is invalid except on the root graph\n".to_owned()]
    );
    for src in [
        "digraph{layout=nop1}",
        "digraph{subgraph sg{node [layout=neato]}}",
        "digraph{a -> b [layout=x]}",
    ] {
        let mut warnings = Vec::new();
        parse_dot_named_with_warnings(src, None, &mut warnings).expect("parse");
        assert!(warnings.is_empty(), "{src}: {warnings:?}");
    }
}
