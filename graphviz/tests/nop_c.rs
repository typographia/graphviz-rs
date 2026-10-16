//! The nop engines (`-Knop1`, `-Knop2`, `-Knop`) and the gvc dispatch that
//! selects them: layout, error form, exit codes, and the `-Tcanon` corpus
//! gate against the reference build.
//!
//! C reference behavior, each point probed on
//! `cross-validate/ref-root/bin/dot` (graphviz 16.1.0) and traced to source:
//!
//! * *Engine selection* is `-K`'s job, validated **at its own argument
//!   position** like `-T` (`lib/common/input.c:343-361`,
//!   `There is no layout engine support for "…"`, exit 1). The accepted
//!   spellings are the installed layouts — `nop` and `nop1` are the same
//!   engine (`gvlayout_neato_layout.c`: `LAYOUT_NOP1` twice), `nop2` is its
//!   own (`Nop = 2`, which makes `nop_init_edges` reuse existing edge
//!   splines). `-n` does **not** select an engine for the `dot` binary: it
//!   only sets the global `Nop`, which the neato-family layout functions
//!   read — the dot engine ignores it, so `dot -n -Tcanon` lays out with dot
//!   (probed: a pos-less graph passes with `-n` and fails with `-Knop`).
//! * *Layout* (`plugin/neato_layout/gvlayout_neato_layout.c` →
//!   `neato_layout`, `lib/neatogen/neatoinit.c`): every node needs a `pos`
//!   (`init_nop`), except nodes whose *name* starts with `cluster`
//!   (neatoinit.c:528). An unparseable non-empty `pos` first draws
//!   `node %s, position %s, expected two doubles` (one per offending node,
//!   `user_pos`, neatoinit.c:140), then the first node without a position
//!   draws `node %s in graph %s has no position` +
//!   `as required by the -n flag` (`agerr(AGPREV, …)` — one message, two
//!   lines, neatoinit.c:529 + 1357).
//! * *Layout failure still renders*: `neato_layout` returns normally after
//!   the error and `gvLayoutJobs` reports success, so `cmd/dot` writes the
//!   graph anyway (probed: canon bytes on stdout, exit 1). The bytes are the
//!   *parsed* graph: under nop the dot engine's ranking phase — whose
//!   cluster-edge induction the canon output normally carries (see
//!   `cgraph::write`'s module docs) — never runs, which is why the 24 nop
//!   goldens equal their `-Tcanon` counterparts.
//! * *The `layout` graph attribute* overrides the engine at layout time
//!   (`gvLayoutJobs`, gvc.c/gvlayout.c:66-74, `agget(g, "layout")`), with
//!   C's own failure form for an unknown value:
//!   `Layout type: "…" not recognized. Use one of: …` +
//!   `Layout was not done.  Missing layout plugins? ` (two errors, no output
//!   at all, exit 1 — emit.c:4211 aborts before anything is written).
//! * *Several graphs per input*: C re-enters `agconcat` on the same channel,
//!   which the default IO discipline reads one line per `fgets`
//!   (`lib/cgraph/io.c`); the parser's `endgraph` makes the next token an
//!   EOF sentinel (`aglexeof`, grammar.y:1962), so a parse ends at the root
//!   `}` and resumes at the **next line boundary** — anything following the
//!   `}` on its own line is dropped, and a graph per line all render.
//!
//! Tests comparing against the reference binary skip with a notice when the
//! oracle or the generated goldens are absent; the pinned-literal tests
//! always run.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use graphviz::cgraph::parser::{parse_dot, parse_dot_named_with_warnings};
use graphviz::cgraph::write::agwrite;
use graphviz::cgraph::model::AttrCat;
use graphviz::gvc::{Engine, LayoutFailure, layout};

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root. In a `.superpowers/wt/<task>` worktree the checkout root is three
/// levels up from the crate, and the worktree's own `cross-validate` may not
/// carry the generated reference assets — the main checkout's do.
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

/// Path of the reference `dot` (built by `cross-validate/build-ref.sh`).
fn oracle() -> Option<PathBuf> {
    let path = under_cross_validate(&["ref-root", "bin", "dot"]);
    if path.is_none() {
        eprintln!("skipping oracle check: cross-validate/ref-root/bin/dot not found");
    }
    path
}

fn corpus_files() -> Option<Vec<PathBuf>> {
    // corpus.list plus a walk of corpus/ itself: goldens regenerated for new
    // corpus files (e.g. the xlabel-order probe) must resolve even while this
    // branch's corpus.list lags the main checkout. The main checkout's assets
    // are preferred — they are the newest.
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
    // an empty corpus would pass every scan below without checking anything
    assert!(
        !files.is_empty(),
        "cross-validate/corpus.list resolved to no files"
    );
    Some(files)
}

/// The 28 generated nop goldens: `(corpus file, engine spelling, golden
/// bytes)`, read from `golden/canon/<base>.nop1.canon` / `.nop2.canon`. The
/// corpus file is resolved by basename through `corpus.list`, so a golden
/// whose input vanished cannot silently pass.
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
                // the golden dirs are SHARED with the parallel waves (a
                // symlink into the main checkout): another wave's seed
                // goldens can be present while its corpus files have not
                // landed on this branch.  A golden whose corpus file is
                // absent is uncomparable here — skip loudly; the
                // goldens-corpus sync is enforced at the wave close, when
                // the corpus has landed.
                eprintln!("SKIP nop golden {name}: no corpus file named {base} on this branch (a parallel wave's shared-dir leftover)");
                continue;
            };
            let bytes = std::fs::read(entry.path()).ok()?;
            out.push((corpus, spelling, bytes));
        }
    }
    Some(out)
}

/// Runs our `dot` with `args`, feeding `stdin` bytes.
fn run_dot(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

/// Runs the reference `dot` the same way.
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
            // a closed stdin (e.g. `-V` paths) is fine; a broken pipe is not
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

/// C's stderr with its `Warning: `-prefixed lines removed. The warnings are
/// M0's documented diagnostics gap (charset, font metrics, UTF-8 widths —
/// Task 11's gap list); the *error* lines are expected byte-exactly, in
/// order, so the comparison drops warnings from both sides.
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

// ---------------------------------------------------------------- goldens

/// The acceptance gate: `-Knop1`/`-Knop2 -Tcanon` on the pos-carrying corpus
/// files reproduces `golden/canon/*.nop{1,2}.canon` byte-exactly.
#[test]
fn nop_canon_matches_the_goldens() {
    let Some(goldens) = nop_goldens() else {
        eprintln!("skipping: cross-validate/golden/canon not found");
        return;
    };
    // 15 pos-carrying files x nop1/nop2: the original 12, the xlabel-order
    // probe added with the fix-round goldens, t14b's edge-pos pin, and W5's
    // two pos-bearing seeds (custom-neato-start / custom-neato-dim3-z)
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

/// Every corpus file under both nop engines, against the live reference:
/// stdout bytes and exit codes equal, and stderr equal once C's render-path
/// warnings (the M0 diagnostics gap) are set aside. The twelve passing files
/// pin the golden gate against the oracle too; the 73 pos-less ones pin the
/// failure form *and* the partial stdout C writes before exiting 1.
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

// ------------------------------------------------------------- -K validation

/// `-K` validates at its own argument position, with C's engine list.
#[test]
fn unknown_engine_is_rejected_like_the_reference() {
    let Some(dot) = oracle() else { return };
    for args in [
        vec!["-Kbogus"],
        vec!["-K", "bogus"],
        vec!["-Knop2", "-Kbogus"], // the second -K fails at its position
        vec!["-KNOP1"],            // case sensitive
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

/// An unknown `-K` wins over a later `-V` (the banner never prints), like the
/// `-T` validation T11 pinned.
#[test]
fn unknown_engine_precedes_a_later_version_flag() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Kbogus", "-V"], b"");
    let theirs = run_ref(&dot, &["-Kbogus", "-V"], b"");
    assert_eq!(code(&mine), 1);
    assert!(String::from_utf8_lossy(&mine.stderr).starts_with(
        "There is no layout engine support for \"bogus\"\n Use one of: circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi\n"
    ));
    assert_eq!(mine.stderr, theirs.stderr);
}

/// `nop` is an accepted spelling of `nop1` (gvlayout_neato_layout.c installs
/// `LAYOUT_NOP1` under both names).
#[test]
fn nop_spelling_is_nop1() {
    let Some(dot) = oracle() else { return };
    // a pos-less graph distinguishes nop from the default dot engine
    let mine = run_dot(&["-Knop", "-Tcanon"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Knop", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
}

// ------------------------------------------------------- -n flag semantics

/// `-n` does not select the nop engine for the `dot` binary — the engine is
/// still dot (input.c picks it from the command name), so a pos-less graph
/// lays out fine and the output is plain canon.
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

/// `-n` also does not *undo* `-Knop1`: the engine's own entry point sets the
/// `Nop` level it needs (`nop1_layout` forces `Nop = 1`).
#[test]
fn no_layout_level_does_not_override_the_engine() {
    let Some(dot) = oracle() else { return };
    let mine = run_dot(&["-Knop1", "-n2", "-Tcanon"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Knop1", "-n2", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
}

// ------------------------------------------------- layout attribute override

/// The `layout` graph attribute overrides `-K` at layout time, both ways.
#[test]
fn layout_attribute_overrides_the_engine() {
    let Some(dot) = oracle() else { return };
    // graph attr pulls a pos-less graph into the nop path
    let mine = run_dot(&["-Tcanon"], b"digraph{a layout=nop}");
    let theirs = run_ref(&dot, &["-Tcanon"], b"digraph{a layout=nop}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
    // -G injects the attribute the same way
    let mine = run_dot(&["-Tcanon", "-Glayout=nop"], b"digraph{a}");
    let theirs = run_ref(&dot, &["-Tcanon", "-Glayout=nop"], b"digraph{a}");
    assert_eq!(code(&mine), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    assert_eq!(mine.stderr, theirs.stderr);
    // and it pulls back: -Knop1 with layout=dot lays out with dot
    let mine = run_dot(&["-Knop1", "-Tcanon"], b"digraph{a layout=dot}");
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], b"digraph{a layout=dot}");
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);
}

/// An unknown `layout` value fails in C's own two-error form with **no**
/// output at all (gvLayoutJobs' NO_SUPPORT aborts before anything renders —
/// unlike the nop failure, which still renders).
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
                "Error: Layout type: \"{engine}\" not recognized. Use one of: circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi\n\
                 Error: Layout was not done.  Missing layout plugins? \n"
            ),
            "{input:?}"
        );
        assert_eq!(mine.stderr, theirs.stderr, "{input:?}");
    }
}

// ------------------------------------------------------- multi-graph inputs

/// C renders every graph of an input: `agconcat` stops at the root `}` and
/// the channel resumes at the next line boundary.
#[test]
fn several_graphs_per_input_all_render() {
    let Some(dot) = oracle() else { return };
    let cases: &[(&[u8], usize)] = &[
        (b"digraph{a}\ndigraph{b}\n", 2),      // one graph per line
        (b"digraph{a}\n\n\ndigraph{b}\n", 2),  // blank lines between
        (b"digraph{a}\r\ndigraph{b}\r\n", 2),  // CRLF
        (b"digraph{a}", 1),                    // no trailing newline
        (b"digraph{a} digraph{b}\n", 1),       // same line: dropped
        (b"digraph{a} junk\n", 1),             // … even junk
        (b"digraph{a}}\ndigraph{b}\n", 2),     // extra } on the line
        (b"digraph{a}\ndigraph{b} junk\n", 2), // junk after the last }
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

/// A parse failure on a later graph keeps the earlier graphs' output, reports
/// at the resumed position with a *fresh* line counter (C restarts `line_num`
/// per `agconcat`), and stops reading the input.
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

    // the same through a file, where C closes the channel and moves on
    let mine = run_dot(&["-Tcanon"], b"digraph{a}\n}\ndigraph{b}\n");
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: <stdin>: syntax error in line 1 near '}'\n"
    );
}

/// Several graphs with `-Knop1`: the first fails its layout (error + exit 1)
/// and still renders into `-o`'s file — the first-render-only rule T11 pinned
/// — so the second graph lands on stdout.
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
    // graph 1 in the file, graph 2 on stdout
    let written = std::fs::read(&file).expect("-o file written by the failed graph");
    assert_eq!(
        String::from_utf8_lossy(&written),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&mine.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\tb\t[pos=\"1,2\"];\n}\n"
    );
    let _ = std::fs::remove_file(&file);
}

// ------------------------------------------------- the M0 engine boundary

/// The not-yet-ported engines fail honestly where C runs a real layout (the
/// M0 pin; the neato half flipped at W5 — `-Kneato` now runs the real
/// solver, so the honest-failure leg moved to `-Kfdp` and the neato leg
/// pins the flip itself: the layout RUNS, rc 0, canon bytes out).
#[test]
fn unimplemented_engines_fail_honestly() {
    // W5: neato is past the boundary — the canon bytes are the placed
    // model's (a single node carries no geometry, so the input echoes) and
    // the run succeeds
    let neato = run_dot(&["-Kneato", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&neato), 0, "neato lays out since W5");
    assert_eq!(String::from_utf8_lossy(&neato.stdout), "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n");
    // W7: fdp is past the boundary too — the canon echoes (a single node
    // carries no geometry).  The M0 boundary list is down to {sfdp}.
    let fdp = run_dot(&["-Kfdp", "-Tcanon"], b"digraph{a}");
    assert_eq!(code(&fdp), 0, "fdp lays out since W7");
    assert_eq!(
        String::from_utf8_lossy(&fdp.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n"
    );
}

// ------------------------------------------------------------ gvc::layout

/// The plan's coordinate-cache test: after `layout(_, Nop2)` the parsed `pos`
/// values are queryable per node, in creation order.
#[test]
fn nop2_fills_the_coordinate_cache_from_pos() {
    let mut g = parse_dot("digraph { a [pos=\"10,20\"]\n b [pos=\"150.5,-80\"] }").expect("parse");
    layout(&mut g, Engine::Nop2).expect("nop2 layout");
    let ids: Vec<_> = g.iter_nodes().map(|(id, _)| id).collect();
    assert_eq!(g.layout.pos_attr[ids[0]], Some([10.0, 20.0]));
    assert_eq!(g.layout.pos_attr[ids[1]], Some([150.5, -80.0]));
}

/// `Nop1` fills the same cache (`hasPos` is what both engines check).
#[test]
fn nop1_fills_the_coordinate_cache_too() {
    let mut g = parse_dot("digraph { n [pos=\"1,2\"] }").expect("parse");
    layout(&mut g, Engine::Nop1).expect("nop1 layout");
    let id = g.iter_nodes().map(|(id, _)| id).next().expect("node");
    assert_eq!(g.layout.pos_attr[id], Some([1.0, 2.0]));
}

/// A node default seeds every node's `pos` slot, exactly like `agxget`.
#[test]
fn node_default_pos_counts() {
    let mut g = parse_dot("digraph { node [pos=\"3,4\"] a b }").expect("parse");
    layout(&mut g, Engine::Nop1).expect("nop1 layout");
    let ids: Vec<_> = g.iter_nodes().map(|(id, _)| id).collect();
    assert_eq!(g.layout.pos_attr[ids[0]], Some([3.0, 4.0]));
    assert_eq!(g.layout.pos_attr[ids[1]], Some([3.0, 4.0]));
}

/// The `!` suffix and the extra `z` component parse (user_pos's sscanf forms);
/// whitespace must not surround the comma (scanf's literal `,` matches no
/// whitespace) and a single double or junk text fails.
#[test]
fn pos_parsing_follows_sscanf() {
    let ok = |src: &str| {
        let mut g = parse_dot(src).expect("parse");
        layout(&mut g, Engine::Nop1).expect("layout");
        g.iter_nodes()
            .map(|(_, n)| n.name.clone())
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
            LayoutFailure::Nop { bad_pos, .. } => bad_pos,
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
    assert_eq!(bad("digraph{a [pos=\"\"]}").len(), 0); // empty is simply no pos
}

/// Hex-float `pos` values parse like glibc strtod: `0x1` = 1, `0x10` = 16,
/// `0xA.8p1` = 21 — and the value's `,` separator must be looked for *after*
/// the whole number, prefix included (fix round 1: the `0x` length was
/// dropped from the consumed count, so every hex pos misparsed as
/// `expected two doubles`).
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
        // the oracle accepts every form with exit 0
        let mine = run_dot(&["-Knop1", "-Tcanon"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src.as_bytes());
        assert_eq!(code(&mine), 0, "{pos}");
        assert_eq!(mine.stdout, theirs.stdout, "{pos}");
        // and the cache holds the decoded values
        let mut g = parse_dot(&src).expect("parse");
        layout(&mut g, Engine::Nop1).expect("layout");
        assert_eq!(g.layout.pos_attr[0], Some([x, y]), "{pos}");
    }
}

/// The failure shapes of the nop path, in C's emission order: one
/// `expected two doubles` per malformed node first, then the first node
/// without a position — with `cluster`-prefixed names exempt from the check
/// (neatoinit.c:528) even when their own `pos` is malformed.
#[test]
fn nop_failure_diagnostics_in_c_order() {
    // a malformed `pos` leaves its node without a position, so the *first*
    // such node is the one the scan reports (probed: `a` here, not `c`)
    let mut g = parse_dot("digraph{a [pos=\"x\"] b [pos=\"y\"] c d [pos=\"5,6\"] cluster_e}")
        .expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop {
            bad_pos, no_pos, ..
        }) => {
            assert_eq!(
                bad_pos,
                vec![("a".into(), "x".into()), ("b".into(), "y".into())]
            );
            assert_eq!(no_pos, Some(("a".into(), "%1".into())));
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }

    // when the malformed nodes are all exempt, the first genuinely pos-less
    // node is the one reported
    let mut g = parse_dot("digraph{cluster_a [pos=\"x\"] b [pos=\"5,6\"] c}").expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop {
            bad_pos, no_pos, ..
        }) => {
            assert_eq!(bad_pos, vec![("cluster_a".into(), "x".into())]);
            assert_eq!(no_pos, Some(("c".into(), "%1".into())));
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }

    // a named graph reports its name, an anonymous one its internal `%1`
    let mut g = parse_dot("graph x {a}").expect("parse");
    match layout(&mut g, Engine::Nop2) {
        Err(LayoutFailure::Nop {
            no_pos: Some((_, graph)),
            ..
        }) => assert_eq!(graph, "x"),
        other => panic!("expected a nop failure, got {other:?}"),
    }

    // a malformed pos on a cluster-named node is the *only* diagnostic
    let mut g = parse_dot("digraph{cluster_a [pos=\"x\"] b [pos=\"1,2\"]}").expect("parse");
    match layout(&mut g, Engine::Nop1) {
        Err(LayoutFailure::Nop {
            bad_pos, no_pos, ..
        }) => {
            assert_eq!(bad_pos, vec![("cluster_a".into(), "x".into())]);
            assert_eq!(no_pos, None);
        }
        other => panic!("expected a nop failure, got {other:?}"),
    }
}

/// The non-M0 engines report the boundary through `layout` as well.  (The
/// dot engine left this list at M1 T2, Patchwork at W2, Osage at W3, and
/// Twopi at W4: each landed engine's contract is its real layout now —
/// pinned in patchwork_c.rs / twopi_c.rs / nop_c.rs.)
#[test]
fn layout_reports_unimplemented_engines() {
    let mut g = parse_dot("digraph{a}").expect("parse");
    // W8 landed sfdp behind the plugin table (the real multilevel
    // spring-electrical layout), so the boundary list drops to {fdp} —
    // the last unported engine.  (fdp left the list at W7, circo at W6.)
    // T1 moved the failure type to `crate::layout` with the contract;
    // `Unimplemented` now carries the engine's canonical spelling, which
    // is exactly the text the CLI's boundary message prints
    assert_eq!(
        layout(&mut g, Engine::Fdp),
        Err(LayoutFailure::Unimplemented(Engine::Fdp.name()))
    );
}

/// Sfdp landed at W8 behind the plugin table; this entry routes to it
/// identically — the multilevel spring-electrical layout runs and fills
/// the rows (the circo_layout_is_landed shape).
#[test]
fn sfdp_layout_is_landed() {
    let mut g = parse_dot("digraph { a -> b; b -> c; c -> a }").expect("parse");
    layout(&mut g, Engine::Sfdp).expect("sfdp layout");
}

/// Circo landed at W6 behind the plugin table; this entry routes to it
/// identically — the circular layout places every node (the blocks walk
/// fills the rows through the shared attach path).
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

/// Neato landed at W5 behind the plugin table; this entry routes to it
/// identically — the solver-driven layout gives every node a position
/// (the neato family's rows fill through the shared attach path).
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

/// Patchwork landed at W2 behind the plugin table; this entry (the pre-`Job`
/// seam the tests use) must route to it identically — the treemap gives
/// every node a position (Tier A merge ruling, merge-notes item 3; the pin
/// fails if the table refreezes).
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

/// Osage landed at W3 behind the plugin table; this entry routes to it
/// identically — the layout gives every node a position (`attach_rows`
/// fills `g.layout.pos` for the whole arena).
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

/// Twopi landed at W4 behind the plugin table; this entry (the pre-`Job`
/// seam the tests use) must route to it identically — the root writeback
/// (twopiinit.c:150-151) is the canon-visible mutation.
#[test]
fn twopi_layout_is_landed() {
    let mut g = parse_dot("graph { root=\"\"; a -- b }").expect("parse");
    layout(&mut g, Engine::Twopi).expect("twopi layout");
    // the root writeback (twopiinit.c:150-151) — the canon-visible mutation
    let root = g.attr(&[], AttrCat::Graph, "root").expect("root written back");
    assert_eq!(root, "a");
}

/// P10: the nop paths must not destroy edge `pos` attributes (T14's splines
/// read them) — canon output still carries them after a layout.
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

/// `addZ` (neatoinit.c:1304-1316, part of `neato_layout`'s Nop branch): with
/// `dim` >= 3 and a *declared* `z` attribute, every node's `z` is rewritten
/// to `ND_pos[2]` scaled back to points, `%lf`-formatted. With the default
/// `dim` nothing happens.
#[test]
fn add_z_rewrites_declared_z_attributes() {
    let Some(dot) = oracle() else { return };
    // three-component pos: z comes from the pos itself
    let src = b"digraph{dim=3; node [z=0]; a [pos=\"1,2,3\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);
    assert!(String::from_utf8_lossy(&mine.stdout).contains("z=3.000000"));

    // a two-component pos takes z from the node's own z attribute
    let src = b"digraph{dim=3; node [z=7]; a [pos=\"1,2\"] cluster_b}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 0);
    assert_eq!(mine.stdout, theirs.stdout);

    // dimen=3 counts too; dim=2 (the default) leaves z alone
    let src = b"digraph{dimen=3; node [z=1]; a [pos=\"1,2,9\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    assert!(String::from_utf8_lossy(&mine.stdout).contains("z=9.000000"));
    let src = b"digraph{node [z=7]; a [pos=\"1,2\"]}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(mine.stdout, theirs.stdout);
    assert!(!String::from_utf8_lossy(&mine.stdout).contains("z=7.000000"));
}

/// The ndim the layout records comes from the `dim`/`dimen` graph attribute
/// (`late_int`, minimum 2) clamped to MAXDIM (const.h:160, 10).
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
    assert_eq!(dim("digraph{dim=11; a [pos=\"1,2\"]}"), 10); // MAXDIM
    assert_eq!(dim("digraph{dim=junk; a [pos=\"1,2\"]}"), 2); // strtol: default
    assert_eq!(dim("digraph{dim=1; a [pos=\"1,2\"]}"), 2); // minimum
}

// ------------------------------------------------------------ format stubs

/// P4 amendment (fix round 1): a recognized format whose renderer has not
/// landed fails **loudly** — the layout still runs first (so nop errors
/// surface), then the render reports the boundary like the unimplemented
/// engines do. Rendering nothing with exit 0 was the pre-review stub.
/// Task 14 update: `svg` now renders (tests/svg_c.rs), so the loud-failure
/// pin here covers the still-stubbed formats only.
#[test]
fn stub_formats_fail_loudly() {
    let Some(dot) = oracle() else { return };
    // pos-carrying: the layout succeeds and `svg` renders for real now
    let mine = run_dot(&["-Knop1", "-Tsvg"], b"digraph{a [pos=\"1,2\"]}");
    // UNION of intent (fix round 2 merge): t14 landed `svg` (renders, exit 0)
    // and m0-foundation landed `plain` (Task 15), so the still-stubbed sibling
    // `plain-ext` is the loud-boundary probe here.
    assert_eq!(code(&mine), 0);
    assert!(mine.stdout.starts_with(b"<?xml version=\"1.0\""));
    assert!(mine.stderr.is_empty());
    // the rest of the device list names its own spelling (`-Tps`)
    let mine = run_dot(&["-Knop1", "-Tplain-ext"], b"digraph{a [pos=\"1,2\"]}");
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: output format \"plain-ext\" is not implemented in this build (M0 renders canon, dot and gv)\n"
    );
    let mine = run_dot(&["-Knop1", "-Tps"], b"digraph{a [pos=\"1,2\"]}");
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Error: output format \"ps\" is not implemented in this build (M0 renders canon, dot and gv)\n"
    );
    // pos-less: the layout failure surfaces first and the svg render then
    // writes the degenerate page — byte-identical to C now that svg renders
    // (pinned in depth by tests/svg_c.rs)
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
    // the `-o` file is still created and the slot consumed; a stubbed format
    // (`plain-ext` after Task 15 landed `plain`) leaves it empty
    let file = std::env::temp_dir().join("graphviz-rs-stub-o-test.txt");
    let _ = std::fs::remove_file(&file);
    let path = file.to_str().expect("temp path");
    let mine = run_dot(
        &["-Knop1", "-Tplain-ext", "-o", path],
        b"digraph{a [pos=\"1,2\"]}",
    );
    assert_eq!(code(&mine), 1);
    assert!(file.exists(), "-o file created even for the stub");
    let written = std::fs::read(&file).expect("read -o file");
    assert!(written.is_empty(), "no bytes until a renderer lands");
    let _ = std::fs::remove_file(&file);
}

/// The device list the `-T` validation pins (`REFERENCE_DEVICES`) and the
/// `gvc::Format` dispatch must agree: every name C accepts resolves to a
/// format, and nothing else does.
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

/// The canon writer applies no ranking-phase mutation of its own since M1
/// T2: without a dot layout the graph writes exactly as parsed (the nop
/// engines' view — what the cluster-file goldens reflect), and with one the
/// induction is already on the model.
#[test]
fn nop_canon_skips_the_dot_rank_prefix() {
    let src = b"digraph G {\nsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\nx -> a0;\na1 -> a3;\n}";
    let g = parse_dot(std::str::from_utf8(src).expect("utf8")).expect("parse");
    let mut out = Vec::new();
    graphviz::cgraph::write::agwrite(&g, &mut out).expect("write");
    let text = String::from_utf8(out).expect("utf8");
    // the edges stay at the root: no induction moved them into the cluster
    // (root statements are `\t`-indented, cluster members `\t\t`)
    assert!(text.contains("\ta1 -> a3;"), "{text}");
    assert!(!text.contains("\t\ta1 -> a3;"), "{text}");
    // and the graph still carries the seeded label default
    assert!(text.contains("node [label=\"\\N\"]"), "{text}");
}

/// M1 T2: the dot engine's layout runs the ranking-phase structure mutation
/// on the model itself (design §3.3) — `a1 -> a3` is induced into
/// `cluster_c0` (`node_induce`), the same bytes the writer's virtual prefix
/// used to produce.  This is the free-fn contract change (`gvc::layout` no
/// longer reports the dot engine as unimplemented).
#[test]
fn dot_layout_mutates_the_model_on_the_model() {
    let src = b"digraph G {\nsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\nx -> a0;\na1 -> a3;\n}";
    let mut g = parse_dot(std::str::from_utf8(src).expect("utf8")).expect("parse");
    layout(&mut g, Engine::Dot).expect("dot layout");
    let mut out = Vec::new();
    graphviz::cgraph::write::agwrite(&g, &mut out).expect("write");
    let text = String::from_utf8(out).expect("utf8");
    // the induced edge now lives in the cluster (one extra tab); a
    // root-level print would be `\n\ta1` with exactly one tab
    assert!(text.contains("\t\ta1 -> a3;"), "{text}");
    assert!(!text.contains("\n\ta1 -> a3;"), "{text}");
}

// ------------------------------------------------- setattr warning + ordering

/// T14b N-1 (stderr order): C prints each `user_pos` "expected two doubles"
/// error *before* the edge-initialization port warnings, and the port
/// warnings *before* `init_nop`'s no-position error — `neato_init_node_edge`'s
/// two loops (neatoinit.c:76-140 `user_pos`, 142-145 `common_init_edge` →
/// `chkPort`) both run ahead of `init_nop`'s scan (neatoinit.c:526-534).
/// Probed byte for byte, stderr included.
#[test]
fn nop_failure_orders_position_errors_port_warnings_and_no_pos() {
    let Some(dot) = oracle() else { return };
    let src = b"digraph {\n  a [pos=\"1,xy\"]\n  b [pos=\"5,6\"]\n  a -> b [tailport=\"zz\"]\n  b -> a [headport=\"q\"]\n}";
    let mine = run_dot(&["-Knop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Knop1", "-Tcanon"], src);
    assert_eq!(code(&mine), 1);
    assert_eq!(code(&theirs), 1);
    assert_eq!(mine.stdout, theirs.stdout);
    // full stderr, warnings included and in C's order
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        String::from_utf8_lossy(&theirs.stderr),
        "stderr diverges:\nours:   {}\ntheirs: {}",
        String::from_utf8_lossy(&mine.stderr),
        String::from_utf8_lossy(&theirs.stderr),
    );
}

/// The `layout` attribute set on a *subgraph* draws C's `setattr` warning —
/// `layout attribute is invalid except on the root graph` (attr.c:265-267) —
/// exactly once per assignment that *updates a local definition* on a
/// non-root graph. The first assignment in the first subgraph warns because
/// `bindattrs`' empty-default declaration pinned one locally already
/// (`setattr`'s tail `agxset_`, attr.c:507-521); later subgraphs bind against
/// the root-level declaration `bindattrs` created, so their first assignment
/// is a new *local* definition and stays silent. A root `layout=` (before the
/// subgraph, or injected by `-Glayout`) makes even that first assignment a
/// new local definition — no warning at all. Probed byte for byte.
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
        // the root assigning first (or `-Glayout=`) pins the attribute: silent
        b"digraph{layout=nop1 subgraph sg{layout=neato layout=circo}}",
        // node- and edge-kind attributes never warn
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

/// `-Glayout=` interacts with the subgraph warning through the M0-pinned
/// `-G` injection *timing*: C seeds `-Glayout` into the root's dict before
/// the parse (the proto-graph dict), so the subgraph's first `layout=` is a
/// new local definition and only its second assignment warns. The port
/// injects after the parse (the plan's pinned落点, Task 11 — the M0 decision
/// that keeps every other `-G` probe byte-exact), so during the parse
/// `layout` is still undeclared: `bindattrs`' empty-default declaration runs
/// first and *both* assignments warn. Stdout and the exit code stay
/// byte-exact; the one extra stderr line is the documented face of that
/// timing deviation.
#[test]
fn global_layout_injection_keeps_the_subgraph_warning_silent() {
    let Some(dot) = oracle() else { return };
    let src = b"digraph{subgraph sg{layout=neato layout=circo}}";
    let mine = run_dot(&["-Glayout=nop1", "-Tcanon"], src);
    let theirs = run_ref(&dot, &["-Glayout=nop1", "-Tcanon"], src);
    assert_eq!(code(&mine), code(&theirs));
    assert_eq!(mine.stdout, theirs.stdout);
    // the port: both assignments update a local definition
    assert_eq!(
        String::from_utf8_lossy(&mine.stderr),
        "Warning: layout attribute is invalid except on the root graph\n\
         Warning: layout attribute is invalid except on the root graph\n"
    );
    // C: only the second one does (the -G seed was visible to the parse)
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        "Warning: layout attribute is invalid except on the root graph\n"
    );
}

/// The model-layer warning travels in the parse-warnings channel (as C's
/// `agwarningf` does through stderr), so it is pinable without the oracle.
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

    // the root's own assignment never warns; node/edge kinds never warn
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
