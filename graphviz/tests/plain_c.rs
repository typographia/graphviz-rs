//! The plain renderer (`-Tplain`, `write_plain`, `lib/common/output.c`) plus
//! the nop1 geometry pipeline whose numbers it prints.
//!
//! C reference behavior, probed on `cross-validate/ref-root/bin/dot`
//! (graphviz 16.1.0) and traced to source:
//!
//! * *Emission order* (`write_plain`, output.c:129-213): `graph <zoom> <W>
//!   <H>` (`%.5g`, `W`/`H` are `PS2INCH(GD_bb.UR)`), then one `node` line per
//!   node in creation order (skipping cluster-collapsed nodes, which the nop
//!   path never creates), then `edge` lines grouped by tail node with each
//!   tail's out-edges ordered by (head seq, edge seq) — cgraph's `e_seq`
//!   tree (`agedgeseqcmpf`), *not* plain creation order — then `stop\n`.
//! * *Geometry* (`neato_layout`'s `Nop` branch, neatoinit.c:1350-1361):
//!   `PSinputscale = 72`, `user_pos` divides the `pos` attribute into inches,
//!   `init_nop(g, 1)` runs `adjustNodes` (the default `overlap` value maps to
//!   `AM_NONE`, i.e. no movement), `compute_bb`, `neato_translate` (bbox LL
//!   to the origin), `neato_set_aspect` (`ND_coord = 72 * ND_pos`) and
//!   `spline_edges0` — straight-line Béziers clipped to the node shapes
//!   (`bezier_clip`'s 0.5pt bisection), arrowhead trims, self arcs
//!   (`selfRight`), and the perpendicular offset for multi-edges
//!   (`makeStraightEdges`). `gv_postprocess(g, 0)` then runs `addXLabels`,
//!   whose xlabel solver (`lib/label/xlabels.c`) positions every unset edge
//!   label at the edge midpoint ± half the label size and grows the bbox.
//! * *Layout failure still renders*: after `init_nop`'s position error the
//!   coordinates were never copied (`ND_coord` stays zero), `GD_bb` is zero,
//!   edges have no splines and the label block of the edge line still prints
//!   (`<label> 0 0`), but the `edge tail head n points` prefix does not —
//!   probed byte-exactly below, like the canon failure path.
//!
//! Tests comparing against the reference binary skip with a notice when the
//! oracle or the generated goldens are absent.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// Every corpus file, in `corpus.list` order (upstream first, then custom).
fn corpus_files() -> Option<Vec<PathBuf>> {
    let root = under_cross_validate(&[])?;
    let list = std::fs::read_to_string(under_cross_validate(&["corpus.list"])?).ok()?;
    let mut ordered = Vec::new();
    for name in list.split('\n') {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        // list entries are spelled `corpus/<file>.gv` or `<file>.gv`
        let rel = name.strip_prefix("corpus/").unwrap_or(name);
        let path = root.join("corpus").join(rel);
        if path.exists() {
            ordered.push(path);
        }
    }
    Some(ordered)
}

/// The twelve `-Knop1 -Tplain` goldens paired with their corpus file.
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

/// The acceptance gate: `-Knop1 -Tplain` on the twelve pos-carrying corpus
/// files reproduces `golden/plain/*.gv.plain` byte-exactly.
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

/// Every corpus file against the live reference: stdout bytes and exit codes
/// equal, and stderr equal once C's render-path warnings are set aside. The
/// twelve pos-carrying files pin the golden gate against the oracle too; the
/// pos-less ones pin the failure form *and* the partial plain stdout C
/// writes before exiting 1.
#[test]
fn plain_matches_the_reference_on_the_corpus() {
    let Some(dot) = oracle() else { return };
    let Some(files) = corpus_files() else { return };
    let mut failures = 0;
    for path in &files {
        let bytes = std::fs::read(path).expect("read corpus file");
        // `charset=latin1` runs C's latin1ToUTF8 recovery, whose bytes for
        // multi-byte input are not reproducible here (module docs); one file
        // in the corpus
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

// ------------------------------------------------------- failure path pins

/// A graph whose nodes lack `pos` still renders partial plain stdout with
/// exit 1: coordinates and the bounding box stay zero (the layout died
/// before `ND_coord` was ever assigned), but node lines carry the full
/// label-driven sizes and each edge line degrades to `<label> 0 0` — the
/// `edge tail head n points` prefix lives inside the `ED_spl(e)` block
/// (output.c:184-199) and disappears with it.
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

/// The order-sensitive corpus pin: a labeled edge whose label placement
/// depends on the xlabel solver's candidate scan order (Hilbert-keyed R-tree
/// insertion, equal keys in reverse insertion order, leaf scan reversed) and
/// on the per-node interleaving of the placement objects. The generated
/// golden pins the solver's chosen position.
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

/// Several graphs per input render one plain document per graph, byte-exact
/// (C's per-job `write_plain`).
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

/// `size` reaches plain output as the `graph <zoom>` line's first number
/// (output.c:141, `job->zoom`): the W2 B4 fix replaced the old loud refusal
/// with C's actual behavior — the size-fit zoom PRINTS (a shrinking
/// `size="1,1"` on a 254×136 bb prints `graph 0.28346 …`, probed), a
/// non-fitting size keeps 1, and every arm byte-matches the oracle.  The
/// old assertion (the refusal's exit code + stderr) is superseded: coming
/// back stronger as a full byte gate on both arms (RULEBOOK §7.5).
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
    // the failed-layout path never scales (GD_bb is 0×0, so `size` becomes
    // the box size): the port keeps the degenerate form, zoom 1 (probed)
    let failing = b"digraph{size=\"1,1\"; a; b [pos=\"100,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tplain"], failing);
    assert_eq!(code(&ours), 1);
    assert!(
        String::from_utf8_lossy(&ours.stdout).starts_with("graph 1 0 0"),
        "the degenerate page keeps zoom 1"
    );
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tplain"], failing);
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}

/// The entity fold in the plain path matches the reference: numeric and named
/// references decode through `htmlEntityUTF8` (probed: `A&#;B&copy;C` sizes
/// and prints as `A&B©C`), and a valueless reference leaves a bare `&`.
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

/// N-1/N-5 on the plain surface: the self-arc router family follows the port
/// sides (a `tailport=n, headport=w` arc mirrors left — probed against the
/// oracle), and a `viewport` zoom component prints on the `graph` line
/// (output.c:141): `viewport="1,1,0.5"` → `graph 0.5 …`.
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

// ---------------------------------------------------------------- fix round 4

/// Fix round 4 (F-1 + the round-3 item, plain surface): `record_port`'s
/// unknown-field branch passes the **portname** to `compassPort`
/// (shapes.c:3751-3753) — a non-field spelling on a record node aims at the
/// whole record box's compass point instead of silently becoming a dyna
/// center port — and the `rv = 1` warning (`unrecognized`, shapes.c:362-365)
/// is reachable in the plain renderer too.  Every case here diverged at
/// `fb33aa2` (the plain renderer emitted no warning at all).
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

/// The reviewer's F-1 repro, with its probed numbers pinned: records on both
/// ends, `tailport=n, headport=n` — C's page is 3.5278×0.92917 and the edge
/// is anchored at the record top (y 0.69583); the port had page
/// 3.5278×0.70278 with the edge at the center (y 0.35139).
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

/// Fix round 4 (F-2, plain surface): the colon split follows `chkPort`
/// (utils.c:487-505) — poly aims with the *pre*-colon name (shapes.c:2917),
/// record splits field id / compass, and an edge label's `\E` carries no port
/// names at all (the label is made before `chkPort` fills the ports,
/// utils.c:519 vs 556/564).  Every case here diverged at `fb33aa2`.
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

/// Fix round 4 (F-3, plain surface): `selfRight`'s `case 32: case 65:` flip
/// (splines.c:1005-1010) — exact box corners share a y, so these two ordered
/// pairs reverse the arc's direction.  Diverged at `fb33aa2`.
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

// ---------------------------------------------------------------- fix round 5

/// Fix round 5 (plain surface): the label escape pipeline.  Node labels
/// collapse `\T`/`\H`/`\L` to the bare letter (labels.c:296-321 keeps the
/// literal defaults for a node), `\\` collapses to one backslash and its
/// **label text** keeps both (`write_plain` canonifies the pre-collapse
/// `label->text`, so `-Tplain` prints `"a\\b"`); edge labels substitute the
/// endpoint names for `\T`/`\H` but keep `\N`/`\L` literal.  Every case here
/// diverged at `7863b9e`.
#[test]
fn label_escapes_match_the_reference_in_plain() {
    let Some(dot) = oracle() else { return };
    // (source, oracle stdout bytes — C's own output for these is
    // deterministic because every decoded text forces quoting via its
    // backslash or `%`)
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

/// Fix round 5 (plain surface): the found-field compass warning
/// (shapes.c:3747-3750) reaches `-Tplain` stderr from the same init-time
/// pass, and the degenerate document stays byte-exact.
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

/// `job->zoom` is `init_job_viewport`'s `size` fit over `job->bb`, and
/// `job->bb` is the graph box grown by `job->pad` (emit.c:3371-3372).  The
/// dot core's `default_pad` is 0, so a graph that never sets `pad` hides the
/// term; with `pad` set the fit has to include it, and the `graph` line
/// reports the result.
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
        for args in [
            ["-Tplain"],
            ["-Tdot"],
            ["-Tsvg"],
            ["-Tcanon"],
            ["-Tcmapx"],
        ] {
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
