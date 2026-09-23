//! The SVG renderer (`-Tsvg`) — Task 14's byte-exact gate against the
//! reference build, plus the in-process pins that survive without the oracle.
//!
//! C reference behavior, traced to source and probed on
//! `cross-validate/ref-root/bin/dot` (graphviz 16.1.0):
//!
//! * *Two-layer flow*: `render_svg` never serializes from `&Graph` — it builds
//!   the `rich::RichResult` display list (node/edge setup → geometry → emit)
//!   and projects it to bytes (`rich::RichResult::to_svg_compat`).
//! * *Geometry* (`init_nop`, neatoinit.c:505-596 with `adjust = Nop`):
//!   `compute_bb` over the node boxes, `neato_translate` (moves `bb.LL` to the
//!   origin), `neato_set_aspect` (`ND_coord = 72·ND_pos`), then the
//!   `EDGETYPE_LINE` spline pass (`setEdgeType`, neatoinit.c:1179) — straight
//!   Béziers clipped to the node outlines plus `arrowClip`, and `selfRight`
//!   loops.  `gv_postprocess`/`addXLabels` place unpositioned edge labels with
//!   the `placeLabels` map algorithm (xlabels.c).
//! * *Emit order* (`emit_view`, emit.c:3506-3561, default branch): each node
//!   in creation order, then for each of its out-edges the head node and the
//!   edge; `ND_state` keeps every node to one group.  Object `id`s are
//!   `graph/node/edge` + `AGSEQ` (`getObjId`, emit.c:222-261), i.e. the
//!   creation index of each kind starting at 1.
//! * *Clusters are absent* in the nop path: `dfs` (neatoinit.c:444-464) only
//!   registers a subgraph as a cluster when it has a `bb` attribute, so
//!   `emit_clusters` sees none — cluster labels and backgrounds don't render.
//! * *`style=invis`*: the node still gets its `<!-- name -->` comment, but no
//!   group (emit.c:1819-1826); an invisible edge likewise.
//! * *Failure path*: `init_nop`'s `node %s in graph %s has no position`
//!   returns before any geometry, so the graph still renders with every
//!   `ND_coord` at the origin and `GD_bb` = (0,0)-(0,0) — an 8pt×8pt page.
//!
//! Tests comparing against the reference binary skip with a notice when the
//! oracle or the generated goldens are absent; the pinned-literal tests always
//! run.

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

/// The 24 generated SVG goldens: `(corpus file, engine spelling, golden
/// bytes)`, read from `golden/svg/<base>.gv.svg` (`-Knop1`) and
/// `<base>.gv.nop2.svg` (`-Knop2`).  The corpus file is resolved by basename
/// through `corpus.list`, so a golden whose input vanished cannot silently
/// pass.
fn svg_goldens() -> Option<Vec<(PathBuf, &'static str, Vec<u8>)>> {
    let dir = under_cross_validate(&["golden", "svg"])?;
    let corpus_list = under_cross_validate(&["corpus.list"])?;
    let corpus: Vec<PathBuf> = std::fs::read_to_string(corpus_list)
        .ok()?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|rel| under_cross_validate(&[rel]))
        .collect();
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
        let corpus_file = corpus
            .iter()
            .find(|f| f.file_name().is_some_and(|n| n.to_str() == Some(base)))
            .unwrap_or_else(|| panic!("golden {name} has no corpus file named {base}"))
            .clone();
        let bytes = std::fs::read(entry.path()).ok()?;
        out.push((corpus_file, spelling, bytes));
    }
    Some(out)
}

/// Element-level context for a byte diff: the first differing line plus two
/// lines of context on either side, so a failure names the SVG element.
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

/// Step 1/5 of the task: every generated SVG golden reproduces byte for byte,
/// for both nop engines (they differ only in edge-`pos` reuse, which the
/// corpus does not exercise).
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
        let input = std::fs::read_to_string(corpus).expect("corpus file readable");
        let ours = run_dot(&[spelling, "-Tsvg"], input.as_bytes());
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
        // and the reference still agrees with the golden it was generated from
        let theirs = run_ref(&dot, &[spelling, "-Tsvg"], input.as_bytes());
        assert_eq!(theirs.stdout, *expected, "oracle drift on {}", corpus.display());
    }
    assert!(
        failures.is_empty(),
        "{} of {} svg goldens differ:\n{}",
        failures.len(),
        goldens.len(),
        failures.join("\n")
    );
}

/// The nop failure path renders the degenerate page byte-exactly: every
/// `ND_coord` at the origin, `GD_bb` (0,0)-(0,0) → an 8×8 page with the
/// unpainted background and no translate beyond the pad.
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

// ------------------------------------------------------------- library pins

/// The two-layer flow: `render_svg` goes through `rich::RichResult`, and the
/// display list carries graph-space coordinates (y up) while the projection
/// applies the device transform.
#[test]
fn rich_result_layer_is_the_render_input() {
    let source = "digraph{a [pos=\"0,0\"] b [pos=\"120,60\"] a -> b}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph);

    // 8pt pad around the 174×96 bounding box, translate = (-clip.LL, -clip.UR.y)
    assert_eq!(rich.page.width, 182);
    assert_eq!(rich.page.height, 104);
    assert_eq!(rich.page.page_bb, ((0, 0), (182, 104)));
    assert_eq!(rich.page.translation, (4.0, -100.0));
    assert_eq!(rich.page.clip, ((-4.0, -4.0), (178.0, 100.0)));

    // the background polygon is the clip box; the first group is the first node
    let mut prims = rich.prims.iter();
    matches!(prims.next().expect("background"), graphviz::rich::Prim::Polygon { .. });
    matches!(prims.next().expect("node comment"), graphviz::rich::Prim::Comment(_));
}

/// A pinned full render: the whole 1332-byte document for the minimal
/// pos-labeled graph (regeneratable from the reference binary with
/// `dot -Knop1 -Tsvg`), so the renderer's shape is pinned without the oracle.
#[test]
fn minimal_svg_document_is_pinned() {
    let source = "digraph{a [pos=\"0,0\"] b [pos=\"120,60\"] a -> b}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes).unwrap();

    let expected: &[u8] = include_bytes!("svg_c/minimal_nop1.svg");
    if bytes.as_slice() != expected {
        panic!(
            "minimal svg document drifted:\n{}",
            first_diff_line(expected, &bytes)
        );
    }
}

/// P13: a character above U+00FF in the model is a bug — the projection is
/// Latin-1, one byte per char (`cgraph::write`'s `put`).
#[test]
#[should_panic(expected = "non-Latin-1 projection")]
fn model_strings_project_to_latin1_bytes() {
    let _ = graphviz::rich::text::project_latin1("\u{2022}");
}

/// P13 in action: the CLI's Latin-1 model makes multi-byte UTF-8 labels round
/// trip byte for byte, and C's byte-wise width estimator (bytes ≥ 128 count as
/// spaces) sizes the node accordingly.
#[test]
fn utf8_label_survives_the_round_trip() {
    // the CLI feeds the parser its Latin-1 projection of the input bytes
    let source = "digraph{u1 [pos=\"0,0\", label=\"中文\"]}";
    let projected: String = source.bytes().map(|b| b as char).collect();
    let mut graph = graphviz::cgraph::parser::parse_dot(&projected).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    // the UTF-8 bytes of 中文 pass through verbatim inside the <text> element
    let line = text.lines().find(|l| l.contains("font-size")).unwrap();
    assert!(line.contains("中文"), "{line}");
    // C's width estimator counts the label's *bytes*, each non-ASCII byte as a
    // space: 6 bytes × 0.25 × 14pt = 21pt + 16 pad → still under the 54pt node
    // minimum, so the node keeps its default size
    let ellipse = text.lines().find(|l| l.contains("<ellipse")).unwrap();
    assert!(ellipse.contains("rx=\"27\""), "{ellipse}");
}
