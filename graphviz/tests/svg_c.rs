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
//!   edge; `ND_state` keeps every node to one group.  The out-edges come from
//!   `agfstout`/`agnxtout`, which walk `g->e_seq` — a Dttree on
//!   `agedgeseqcmpf` (cgraph/edge.c:381-396) — so a tail's out-edges iterate
//!   in ascending (head AGSEQ, edge AGSEQ), regardless of file order.  Object `id`s are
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

/// C's stderr with its `Warning: `-prefixed lines removed — the font-metric
/// estimates the M0 port does not emit are a documented diagnostics gap (the
/// same normalization `nop_c.rs` uses).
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

/// Our `Warning: ` lines must each be matched by C's, with the same
/// multiplicity and in the same relative order — the port never invents a
/// diagnostic (C's extra warnings are the documented gap, not ours).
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

/// Every rendered `<text>` payload in prim order (groups flattened).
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

/// The generated SVG goldens: `(corpus file, engine spelling, golden
/// bytes)`, read from `golden/svg/<base>.gv.svg` (`-Knop1`) and
/// `<base>.gv.nop2.svg` (`-Knop2`).  The corpus file is resolved by basename
/// through `corpus.list`, so a golden whose input vanished cannot silently
/// pass.
fn svg_goldens() -> Option<Vec<(PathBuf, &'static str, Vec<u8>)>> {
    let dir = under_cross_validate(&["golden", "svg"])?;
    // Resolve each golden's input by basename anywhere under corpus/
    // (corpus.list lags new files). The generated assets live in the main
    // checkout and may be newer than this branch's, so prefer the outermost
    // root — the reverse of `under_cross_validate`.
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
        // the golden dirs are SHARED with the parallel waves: another wave's
        // seed goldens can be present while its corpus files have not landed
        // on this branch — skip loudly (the goldens-corpus sync is enforced
        // at the wave close)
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
        // raw bytes: the CLI feeds the file's bytes through the Latin-1 model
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
        // and the reference still agrees with the golden it was generated from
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

/// The corpus scan (every `corpus.list` file, both nop engines). Two regimes:
///
/// * *layout succeeded* (the pos-carrying files): the SVG must match the
///   reference byte for byte — this is the acceptance surface, asserted.
/// * *layout failed* (`node %s in graph %s has no position`): ours must exit 1
///   with the same layout-failure stderr prefix, and then either stop at a P24
///   boundary (exit 1, the M0-boundary report, no bytes — the loud outcome for
///   an unported feature such as a root graph label) or render the degenerate
///   page, which is itself asserted byte for byte. Stdout divergences on
///   either regime are hard failures, never reported-and-ignored.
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
            // the corpus is bytes (Latin1.gv is not UTF-8); the CLI projects
            // them one char per byte
            let input = std::fs::read(corpus).expect("corpus readable");
            let theirs = run_ref(&dot, &[spelling, "-Tsvg"], &input);
            let ours = run_dot(&[spelling, "-Tsvg"], &input);

            if code(&theirs) == 0 {
                // success path: byte-exact
                if ours.stdout != theirs.stdout {
                    failures.push(format!("{spelling} {}", corpus.display()));
                }
                checked += 1;
                continue;
            }
            // failure path: ours must exit 1, carry the same layout-failure
            // stderr prefix, and either stop at a P24 boundary or render the
            // degenerate page
            assert_eq!(code(&ours), 1, "{} {}", spelling, corpus.display());
            // Both sides' stderr go through `error_lines`: C's carry font-
            // metric warnings the M0 port does not emit, and — since the port
            // warnings moved to the init pass — both sides may now carry C's
            // `unrecognized()` port warnings, which the dedicated pins assert
            // verbatim.  What is asserted here on top of the filtered text:
            // every warning *we* print, C prints too (same lines, same
            // multiplicity, same relative order).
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
            // a rendered failure page must be byte-exact too; a divergence
            // here is a failure, never a counted skip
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
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);

    // 8pt pad around the 174×96 bounding box, translate = (-clip.LL, -clip.UR.y)
    assert_eq!(rich.page.width, 182);
    assert_eq!(rich.page.height, 104);
    assert_eq!(rich.page.page_bb, ((0, 0), (182, 104)));
    assert_eq!(rich.page.translation, (4.0, -100.0));
    assert_eq!(rich.page.clip, ((-4.0, -4.0), (178.0, 100.0)));

    // the background polygon is the clip box; the first group is the first node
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

/// A pinned full render: the whole 1332-byte document for the minimal
/// pos-labeled graph (regeneratable from the reference binary with
/// `dot -Knop1 -Tsvg`), so the renderer's shape is pinned without the oracle.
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

/// Fix round 2: `agfstout`/`agnxtout` walk `g->e_seq`, a Dttree on
/// `agedgeseqcmpf` (cgraph/edge.c:381-396) — per tail, out-edges in ascending
/// (head AGSEQ, edge AGSEQ), *not* the order the file listed them.  The nodes
/// here are declared before the edges, so head AGSEQ = declaration order and
/// `a -> c` (declared first) must draw `b` before `c`.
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
    // node a, then its out-edges' heads in AGSEQ order (b before c, though
    // `a -> c` was declared first), each followed by its edge comment
    assert_eq!(
        names,
        ["a", "b", "a->b", "c", "a->c", "d"],
        "out-edges must draw heads in AGSEQ order"
    );

    // and the whole document agrees with the oracle when it is available
    if let Some(dot) = oracle() {
        let input = source.as_bytes();
        let ours = run_dot(&["-Knop1", "-Tsvg"], input);
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], input);
        assert_eq!(ours.stdout, theirs.stdout);
    }
}

/// Fix round 2: an empty text span still advances the label pen but renders
/// nothing (`gvrender_textspan`, gvrender.c:419: `span->str[0]` must be
/// non-NUL) — the record label here begins with two empty lines, so exactly
/// one `<text>` ("Decl") is emitted.
#[test]
fn empty_label_spans_are_not_emitted() {
    let source = "digraph{n [shape=record, pos=\"0,0\", label=\"\\n\\nDecl\"]}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let texts: Vec<&str> = collect_texts(&rich.prims);
    assert_eq!(texts, ["Decl"], "empty spans must not render");

    // the same rule on the plain (non-record) path
    let source = "digraph{n [pos=\"0,0\", label=\"\\n\\nx\"]}";
    let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
    graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    assert_eq!(collect_texts(&rich.prims), ["x"]);
}

/// Fix round 2: records read the *real* rankdir even under the nop engines
/// (`record_init`'s `flip = !GD_realflip`, shapes.c:3672; input.c:636-646
/// stores it), so `|`-separated fields stack horizontally at the default
/// rankdir and vertically under `rankdir=LR`.
#[test]
fn record_orientation_follows_the_real_rankdir() {
    let dim = |source: &str| -> (f64, f64) {
        let mut graph = graphviz::cgraph::parser::parse_dot(source).unwrap();
        graphviz::gvc::layout(&mut graph, graphviz::gvc::Engine::Nop1).unwrap();
        let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
        // the root record outline: the first polygon inside the first
        // node group (the prim list starts with the background polygon)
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
    // "a|b|c": horizontal at the default rankdir, vertical under rankdir=LR
    let (w, h) = dim("digraph{n [shape=record, pos=\"0,0\", label=\"aaa|bbb|ccc\"]}");
    assert!(
        w > h,
        "default rankdir stacks `|` fields horizontally ({w}x{h})"
    );
    let (w, h) = dim("digraph{rankdir=LR; n [shape=record, pos=\"0,0\", label=\"aaa|bbb|ccc\"]}");
    assert!(h > w, "rankdir=LR stacks `|` fields vertically ({w}x{h})");
}

/// T7a: landscape orientation (`rotate`=90 / `orientation` beginning with
/// 'l'/'L' / a true `landscape`; input.c:692-696) rotates through the group
/// transform (`rotate(-90)`), swaps the page dims and takes the rotated
/// translate branch — pinned byte-exact against the oracle.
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

/// The xlabel placer's candidate order and area arithmetic (F1/F2/F3/F4 fix
/// round): the interleaved probe graph must place the labels exactly where C
/// does (skipped when the oracle or the probe corpus is absent).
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

/// F4: `aabbaabb` returns 0 unless the rectangles touch or overlap — two
/// rectangles disjoint in *both* axes must not produce the positive product of
/// two negative gaps (the pre-fix port's phantom area).
#[test]
fn aabbaabb_disjoint_in_both_axes_scores_zero() {
    // [LL.x, LL.y, UR.x, UR.y]
    let here = [0.0, 0.0, 10.0, 10.0];
    // disjoint in both axes: the pre-fix port returned (−990)² > 0 here
    let far = [1000.0, 1000.0, 1010.0, 1010.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, far), 0.0);
    // disjoint in one axis only: also 0 (C's product would be negative)
    let aside = [20.0, 0.0, 30.0, 10.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, aside), 0.0);
    // touching edges: `Overlap` counts it, and the area is 0
    let touching = [10.0, 10.0, 20.0, 20.0];
    assert_eq!(graphviz::common::xlabel::aabbaabb_area(here, touching), 0.0);
    // a real overlap: the intersection area
    let overlapping = [5.0, 5.0, 15.0, 15.0];
    assert_eq!(
        graphviz::common::xlabel::aabbaabb_area(here, overlapping),
        25.0
    );
}

/// F6: `gvputs_xml` escapes the second and further *consecutive* spaces of
/// ids, titles and comments as `&#160;` (gvdevice.c:281-285).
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

/// F7: a shape name C does not know binds the box template and warns with
/// C's own wording (`agwarningf`, shapes.c:3961) on stderr.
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

/// F5: on the nop-failure page an edge with a label still emits its group
/// (comment + `<g id="edge1" class="edge">` + title) because the *unplaced*
/// label's box at (0,0) overlaps the 8×8 clip (`edge_in_box`, emit.c:2686).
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
        ours.stdout
            .windows(b"<g id=\"edge1\" class=\"edge\">".len())
            .any(|w| w == b"<g id=\"edge1\" class=\"edge\">")
    );
}

/// P25: the epsf usershape.  `epsf_init` (psusershape.c:100-120) sizes the
/// node from the file's `%%BoundingBox:` (`PS2INCH`) and `epsf_gencode`
/// (shapes.c:4003-4033) writes the raw `translate newpath user_shape_N`
/// line into the display list — the dot family exports carry it as their
/// FIRST line (the walk runs before `end_job`).  Byte-exact against the
/// reference for the drawing formats, the plain writer, and the
/// missing-shapefile warning (`safefile(NULL)` -> the node keeps its
/// 0.75x0.5 attributes).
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
    // no shapefile: the warning, then the default attribute box
    let theirs = run_ref(&dot, &["-Tplain"], b"digraph{a[shape=epsf]}");
    let ours = run_dot(&["-Tplain"], b"digraph{a[shape=epsf]}");
    assert_eq!(ours.stdout, theirs.stdout);
    assert_eq!(ours.stderr, theirs.stderr);
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        "Warning: shapefile not set or not found for epsf node a\n"
    );
}

/// T8: `star`/`cylinder` render — the `poly_desc_t::vertex_gen` wiring
/// (shapes.c:2215-2224) feeds `poly_init`'s vertex table and the regular
/// polygon walk / CYLINDER `round_corners` arm draws it — byte-exact under
/// both engines.
#[test]
fn star_and_cylinder_render() {
    let Some(dot) = oracle() else { return };
    // the nop leg needs a pos (init_nop's requirement)
    for (src, argv) in [
        ("digraph{a [shape=star label=\"x\"]}", vec!["-Tsvg"]),
        ("digraph{a [shape=cylinder label=\"x\"]}", vec!["-Tsvg"]),
        ("digraph{a [shape=star]}", vec!["-Tsvg"]),
        (
            "digraph{a [shape=cylinder style=filled fillcolor=yellow]}",
            vec!["-Tsvg"],
        ),
        ("digraph{a [shape=cylinder] b->a [tailport=s]}", vec!["-Tsvg"]),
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

/// F8/T7a-3: `style=rounded` renders — the Bézier-rounded perimeter of
/// `round_corners` (shapes.c:709) — byte-exact against the reference, for a
/// polygon shape, an `Mrecord` (whose draw forces the flag, shapes.c:3920)
/// and the `Mcircle` chords (`Mcircle_hack`, shapes.c:547-564).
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
            ours.stdout, theirs.stdout,
            "rounded style diverges for {}",
            String::from_utf8_lossy(src)
        );
    }
}

/// T7a-3: the `option.shape` polygon family draws byte-exact — the SBOLv set
/// (round_corners' switch, shapes.c:908-1889), the five custom outlines
/// (:740-906), the `underline` branch (:3044-3048) and the Mdiamond/Msquare
/// diagonals (`diagonals_draw`, :624-635) — across the style combinations
/// that reach the draw.
#[test]
fn option_shape_polygons_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let shapes = [
        "promoter", "cds", "terminator", "utr", "insulator", "ribosite", "rnastab",
        "proteasesite", "proteinstab", "primersite", "restrictionsite", "fivepoverhang",
        "threepoverhang", "noverhang", "assembly", "signature", "rpromoter", "larrow",
        "rarrow", "lpromoter", "Mdiamond", "Msquare", "Mcircle", "note", "tab", "folder",
        "box3d", "component", "underline",
    ];
    let styles = ["", "style=filled", "style=rounded", "style=\"rounded,filled\""];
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

/// T7a-3: each edge label record carries its own html flag
/// (`make_label(e, str, aghtmlstr(str), …)`, utils.c:519/:525/:533/:539), so
/// an html `headlabel`/`taillabel` sizes and draws as html even when the
/// edge's `label` is plain.
#[test]
fn html_head_and_tail_labels_match_the_reference() {
    // note: an edge `xlabel` is a separate record the port computes but does
    // not draw yet (emit_edge_label(ED_xlabel)) — not part of this pin.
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
                ours.stdout, theirs.stdout,
                "{mode} {src}: {}",
                first_diff_line(&theirs.stdout, &ours.stdout)
            );
        }
    }
}

/// T7a-3: the color scheme is per *object* (`setColorScheme(agget(obj,
/// "colorscheme"))`, emit.c:1781/:3068/:3800) and resolves through the Brewer
/// tables (`color_lib`, colxlate.c:328) — a graph-level scheme is not
/// inherited by nodes, and `fontcolor` resolves through it too.
#[test]
fn colorscheme_is_per_object() {
    let Some(dot) = oracle() else { return };
    for src in [
        // the node's own scheme resolves `color=1` in /rdbu5
        "digraph{ node [style=filled color=1]; a [colorscheme=rdbu5]; b }",
        // the graph-level scheme does not reach the node
        "digraph{ colorscheme=rdbu5; node [style=filled color=1]; a }",
        // the cluster's own scheme reaches its box and label color
        "digraph{ subgraph cluster_0 { colorscheme=rdbu5; color=3; fontcolor=3; label=\"c\"; a } }",
        // and the node scheme resolves the label's fontcolor
        "digraph{ node [colorscheme=rdbu5 color=1 style=filled fontcolor=3]; a [label=\"x\"] }",
    ] {
        let ours = run_dot(&["-Tsvg"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Tsvg"], src.as_bytes());
        assert_eq!(code(&ours), 0, "{src}");
        assert_eq!(
            ours.stdout, theirs.stdout,
            "{src}: {}",
            first_diff_line(&theirs.stdout, &ours.stdout)
        );
    }
}

/// T7a-3: the decorated html-label draw half (emit_html_label,
/// htmltable.c:747-792) — table and cell fills, borders (whole and
/// `SIDES=`-partial), the ROWS/COLUMNS/`<VR>` rule lines, pencolor
/// inheritance and the nested-table z-order.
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
        // the ruled boundary is collected from the whole row list before the
        // cells are marked (htmltable.c:1201-1226): an early rowspan-2 cell
        // picks up a rule declared two rows down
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

/// An edge label's HTML background gradient draws on both paths: C paints a
/// `<linearGradient>` for a colon color list bgcolor wherever it appears
/// (setFill, htmltable.c:348-368), and the pushed obj state has no id, so the
/// defs carry the bare `l_0` (allocObj, htmltable.c:676-712).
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
            text.contains("<linearGradient id=\"l_0\"")
                && text.contains("fill=\"url(#l_0)\""),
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

/// P13: a character above U+00FF in the model is a bug — the projection is
/// Latin-1, one byte per char (`cgraph::write`'s `put`).  The guard is a
/// `debug_assert!`, so the invariant — and this test — only exist in debug
/// builds; a `cfg_attr(ignore)` would still make `cargo test --release --
/// --ignored` run the test and fail on a `should_panic` that cannot fire.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "non-Latin-1 projection")]
fn model_strings_project_to_latin1_bytes() {
    let _ = graphviz::common::shape::text::project_latin1("\u{2022}");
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
    let rich = graphviz::rich::from_graph_post_nop(&graph, graphviz::rich::ImageTarget::Svg, true);
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes, false).unwrap();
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

// ----------------------------------------------------------------- entities

/// The named-entity table (`lib/common/entities.h`), ported whole: byte-sorted
/// for C's `bsearch`, 252 entries, spot-checked values.
#[test]
fn entity_table_is_the_full_transcription() {
    let table = graphviz::common::shape::text::ENTITIES;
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

/// `htmlEntity`'s exact grammar (utils.c:1103-1160): numeric references with
/// C's 7-digit cap, and names of up to 7 bytes through the table.  A
/// reference that *ends* but carries no value (`&#;`, `&#x;`, `&#0;`) is
/// consumed and substituted with nothing — C writes the bare `&` there
/// (probed: `dot -Knop1 -Tsvg` on `label="A&#;B&#x;C&#0;D&amp;E&lt;"`).
#[test]
fn html_entity_grammar_matches_the_reference() {
    let conv = graphviz::common::shape::text::html_entity_utf8;
    let s = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
    // valueless references eat the reference and leave the `&`
    assert_eq!(s(&conv("A&#;B")), "A&B");
    assert_eq!(s(&conv("A&#x;B")), "A&B");
    assert_eq!(s(&conv("A&#0;B")), "A&B");
    // an unterminated or over-long reference stays literal
    assert_eq!(s(&conv("A&#38")), "A&#38");
    assert_eq!(s(&conv("A&#12345678;B")), "A&#12345678;B");
    // the full table decodes beyond the XML set; an 8-byte name does not
    // (C's scan stops at ENTITY_NAME_LENGTH_MAX-1 bytes before the `;`)
    assert_eq!(
        s(&conv("x&copy;y&times;z&mdash;w&not;")),
        "x\u{a9}y\u{d7}z\u{2014}w\u{ac}"
    );
    assert_eq!(s(&conv("p&thetasym;q&theta;r")), "p&thetasym;q\u{3b8}r");
    // and the decoded bytes are the character's UTF-8 sequence
    assert_eq!(conv("&mdash;"), [0xE2, 0x80, 0x94]);
}

/// The reference agrees with the entity fold on a whole document, both label
/// kinds (probed byte for byte; the oracle path skips without it).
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

/// `rotate` reads through `atoi` (input.c:692: `atoi(p) == 90`), so
/// `"90abc"`, `" 90 "`, `"+90"` and `"90.9"` all select landscape and
/// `"-90"`/`"8999"`/`"abc"` do not (probed on the oracle: the emitted
/// `rotate(…)` angle and the swapped page follow the value).  M0 refuses the
/// landscape rendering loudly, so the pin is the boundary report.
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
            rotated,
            landscape,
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

/// `arrowhead`/`arrowtail` go through C's name grammar (arrows.c:160-250):
/// a name that resolves to *no arrow* (`none`, an unknown name — C warns and
/// ignores) or to the plain `normal` arrow renders normally, and a name whose
/// shape this port does not draw (`dot`, `onormal`, …) is the P24 boundary.
/// The attribute is only read on a side that would draw an arrow at all, so
/// an undirected `arrowhead` and `arrowtail` under `dir=forward` are inert
/// (probed on the oracle for each case below).
#[test]
fn arrow_names_follow_the_reference_grammar() {
    // T7a: the full arrow grammar draws (arrows.c:447-1180); every
    // recognized spelling must render byte-exact like the oracle — including
    // the former refusal set.  An unknown name keeps rendering (C warns via
    // agwarningf and ignores), and an attribute whose side draws no arrow
    // anyway (`dir=none`, an undirected graph's `arrowhead`) is never read
    // by C at all.
    let cases = [
        "none", "normal", "mpty", "bogus", "dot", "onormal", "normaltee", "onone",
        "crow", "tee", "box", "diamond", "ediamond", "open", "halfopen", "inv",
        "odot", "invodot", "obox", "vee", "curve", "icurve", "lnormal", "rnormal",
        "boxbox", "crowcrow", "dotdot",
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
    // arrowtail under the default dir is never read; under dir=both it is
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
    // an undirected graph's arrowhead is never read at all
    let source = "graph{a [pos=\"0,0\"]; b [pos=\"200,100\"]; a -- b [arrowhead=dot]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    assert_eq!(code(&ours), 0, "{source}");
    assert!(
        !String::from_utf8_lossy(&ours.stderr).contains("is not implemented in this build")
    );
    if let Some(dot) = oracle() {
        let theirs = run_ref(&dot, &["-Knop1", "-Tsvg"], source.as_bytes());
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout)
        );
    }
}

/// `forcelabels` is read (`postproc.c:563-565`, `late_bool(g, attr, true)`):
/// the default forces every exterior label to some position, `forcelabels=false`
/// leaves labels the placer cannot place unpositioned — so they do not render
/// and the page stays smaller (probed against the oracle).
#[test]
fn forcelabels_defaults_true_and_reads_false() {
    let body = "a [pos=\"0,0\"]; b [pos=\"60,0\"]; c [pos=\"30,40\"]; \
                a -> b [label=\"a very long edge label here\"]; \
                a -> c [label=\"another long label\"]; c -> b [label=\"third\"]";
    let forced = format!("digraph{{{body}}}");
    let unforced = format!("digraph{{forcelabels=false; {body}}}");

    let ours = run_dot(&["-Knop1", "-Tsvg"], unforced.as_bytes());
    let ours_forced = run_dot(&["-Knop1", "-Tsvg"], forced.as_bytes());
    // with the default, every label renders; with false, none of these three
    // does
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

/// The spline pass coalesces parallel edges the way `splineEdges` does: the
/// walk (and so the class leader, and the order members join the
/// `ED_to_virt` chain) runs in `agfstout` order — nodes in creation order,
/// each one's out-edges by (head AGSEQ, edge AGSEQ) — and the chain is
/// leader-first, most-recently-joined-first.  With `pos` given, opposite
/// edges over the same node pair even share one class (all-center ports share
/// `equivEdge`'s key), which is what makes the member order observable
/// (probed against the oracle over a random sweep and the case below).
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
    // and the library pins the shape: four members in one class, and the
    // offsets step `nodesep` apart from the first member's +·(cnt-1)/2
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

/// A layout that failed on the *position scan* renders every `ND_coord` at
/// the origin: `init_nop` returns before `neato_set_aspect` ever assigns
/// coordinates, so nodes that did carry a parseable `pos` still land at 0,0
/// (probed: `digraph{a; b [pos="100,0"]; a->b}` draws two coincident nodes on
/// the degenerate 8×8 page, and `-Tplain` prints `0 0` for both).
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

/// `size` scales the drawing through `init_job_viewport`'s viewport zoom
/// (emit.c:3376-3386) — an unported transform, so a size that would actually
/// scale is the P24 boundary, while a size the drawing already fits renders
/// byte-exactly (probed: `size="1,1"` on a 262×144 page emits
/// `scale(0.274809 0.274809)`, `size="100,100"` emits `scale(1 1)`).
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
    // the failed-layout page scales too: a 4pt size on the degenerate 8×8
    // page is C's `scale(0.5 0.5)` (probed)
    let tiny = b"digraph{size=\"0.05,0.05\"; a; b [pos=\"100,0\"]}";
    let ours = run_dot(&["-Knop1", "-Tsvg"], tiny);
    // `a` has no pos: the nop failure still renders the degenerate page and
    // exits 1 via the recorded-error counter (DEV-009 class 1)
    assert_eq!(code(&ours), 1);
    assert!(
        !ours.stdout.is_empty(),
        "the failed-layout page still renders"
    );
    assert!(
        String::from_utf8_lossy(&ours.stdout).contains("scale(0.5 0.5)"),
        "the degenerate page scales: {:?}",
        String::from_utf8_lossy(&ours.stdout)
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

// ---------------------------------------------------------- P10: edge `pos`

/// P10 (`nop_init_edges` + `user_spline`, neatoinit.c:263-347, 365-418): with
/// `Nop >= 2` an edge `pos` that parses as a 3n+1-point spline is reused
/// verbatim — no shape or arrow clipping, arrows drawn at the `s,`/`e,`
/// anchors — while `Nop = 1` routes the same edge as a straight line.  A
/// malformed `pos` is C's warning-plus-fallback: the edge routes.  The corpus
/// pin is `custom/custom-pos-edge-pos.gv`; this pin adds the mixed
/// (reuse + route) case and the plain n:1 ratio against the oracle.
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
        // the reused spline's first segment is the user's own points (no
        // clipping), so the `d=` payload distinguishes reuse from routing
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
    // a malformed pos falls back to routing on both engines (C warns once)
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

/// N5: the label scan walks each node's out-edges in `agfstout`/`agnxtout`
/// order (postproc.c:491) — ascending (head AGSEQ, edge AGSEQ) — so the label
/// objects feed the placer in dictionary order, not file order.  `a -> c` is
/// declared before `a -> b`, yet `b` precedes `c` in AGSEQ, so the anchors
/// are added `L1` then `L2` (byte-exact against the oracle).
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
    // L1 anchors before L2: the placer sees b's edge first
    let ours_order = l1 < l2;
    // and the emit draws each edge group in the same dict order
    let b_edge = doc.find("a&#45;&gt;b").expect("a->b group");
    let c_edge = doc.find("a&#45;&gt;c").expect("a->c group");
    assert_eq!(
        ours_order,
        b_edge < c_edge,
        "label order follows the dict walk"
    );
}

/// C-1: `nop_init_edges` runs *before* `compute_bb` (neatoinit.c:535 → 552),
/// whose out-edge loop grows `GD_bb` over every `ED_spl` point
/// (utils.c:652-658) — so a reused spline that leaves the node hull grows the
/// page, and when it extends below/left it also moves the translate.
/// Both directions probed against the oracle (page 162×326pt; the downward
/// variant places the nodes at `cy="-300"` with `translate(4 322)`).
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

/// I-2: slots are concatenated with no separator (arrows.c:195-214), so a
/// blank or junk tail is the *next* slot's name and fails to match — and the
/// unknown-shape return keeps every slot accumulated so far.  `"normal "`,
/// `"normal junk"` and `"normal dot"` therefore draw one normal arrow exactly
/// like C (probed, warning included), while `"dot normal"` keeps its DOT slot
/// and reaches the unportable-shape refusal instead of silently drawing
/// nothing.
#[test]
fn arrow_names_keep_accumulated_slots_on_junk_tails() {
    for (value, want) in [
        ("normal ", Ok::<_, ()>(())),
        ("normal junk", Ok::<_, ()>(())),
        ("normal dot", Ok::<_, ()>(())),
        // T7a: the full grammar draws; the junk tail's slot-0 survives with
        // C's stderr warning (arrows.c:206)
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

/// I-1: C's UTF-8 boundary is `v < 0x7F` (utils.c:1239), so `&#127;`/`&#x7f;`
/// emit the (overlong) two-byte sequence `0xC1 0xBF` — one byte more than an
/// ASCII char, which is why C's estimator sizes the label wider (probed: the
/// 276pt page carries C's own "no value for width of non-ASCII character 193"
/// warning, and the bytes are exactly `41 C1 BF 42 C1 BF 43`).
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
    // the raw bytes are not valid UTF-8, so search them directly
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

/// I-5: `makeSelfArcs` calls `updateBB(g, ED_label(e))` after routing each
/// self arc (neatosplines.c:226-244, utils.c:624), so a labeled self-loop
/// grows the page regardless of `forcelabels` — and each member of a
/// multi-self-arc chain positions and pushes with its *own* label.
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
    // the labeled self-loop is what widens the page (105pt, probed)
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

/// I-3: `equivEdge` keys a class on the canonicalized (n1, p1, n2, p2)
/// (neatosplines.c:170-202, `cmpitems` at :121-152) — the resolved port
/// points, not just the node pair — so parallel edges with different
/// `tailport`/`headport` are independent clipped lines, and a compass point
/// resolves through `compassPoint`'s ray clip against the shape's inside
/// test (shapes.c:2650-2672; `IS_BOX` shapes take the exact box corner,
/// shapes.c:2901-2917).  Probed against the oracle in all four variants.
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

/// M-5: `scale` (simpleScale, adjust.c:870-894) rescales the node positions
/// inside `adjustNodes`, which only nop1 reaches — so a scaling `scale`
/// shrinks the nop1 page (probed: 122pt vs 182pt) while nop2 renders it
/// inert; `viewport` (emit.c:3394-3416) overrides the page transform for
/// both engines (probed: a 100×100 page with a shifted focus).
#[test]
fn scale_and_viewport_fitting_follows_the_reference() {
    let body = "a [pos=\"0,0\"]; b [pos=\"120,0\"]; a -> b";
    // scale under nop1 rescales the page, under nop2 stays inert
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
    // viewport overrides the page transform for both engines (init_job_viewport's
    // view/zoom/focus): the page becomes 100x100 and the drawing is clipped to
    // the focus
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
    // identity and junk scales render like the reference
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

/// The eight `overlap=ortho*`/`portho*` modes (adjust.c:923-932 ->
/// constraint.c:522 `cAdjust`): each builds the integer constraint graph on
/// one axis at a time and solves it with the dot network simplex.  `init_nop`
/// reaches the call only under nop1, so nop2 leaves the same attributes
/// inert.  Probed against the oracle on overlapping three-node layouts for
/// both output surfaces.
#[test]
fn overlap_ortho_modes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    let body = "a [pos=\"0,0!\"]; b [pos=\"8,3!\"]; c [pos=\"4,5!\"]; \
                a -> b; b -> c; a -> c";
    for mode in [
        "ortho", "orthoxy", "orthoyx", "ortho_yx", "portho", "porthoxy", "porthoyx", "portho_yx",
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


/// `overlap=vpsc` runs the VPSC block solver (vpscAdjust, adjust.c:637-692):
/// pass 0 is the x solve with the neighbour-list heuristic, pass 1 the plain
/// y solve, both over the same float coordinate view and the same variables.
/// The matrix covers both nop spellings, the devices that print coordinates
/// (svg/plain/dot) and the one that prints only the model (canon), plus the
/// sep/esep forms that change `opt.gap`.
///
/// The graph deliberately has no two nodes sharing an x or a y: a tie there
/// is broken by `CmpNodePos`'s pointer compare, which makes the reference's
/// own output depend on the allocator (see the RULEBOOK's vpsc entry).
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

/// N-2: a `pos` of `nan,0` used to hang `-Tplain` forever — plain's
/// `bezier_clip` exit test (`abs() <= 0.5 &&`) is never true for NaN, where
/// C's `do {} while (fabs(...) > .5 || fabs(...) > .5)` (splines.c:144)
/// terminates.  With that fixed the run completes, `-Tplain` prints the
/// `nan` coordinates like C, and `-Tsvg` *omits* the NaN node entirely (its
/// box fails `node_in_box`'s overlap, emit.c:1808 + 1636-1639), as does the
/// edge whose spline bb is NaN.  The child is polled with a deadline so a
/// regression reports a hang instead of hanging the suite.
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

/// N-1: `makeSelfEdge` (splines.c:1162-1200) picks the self-arc router from
/// the leader's port sides, so `tailport=n, headport=w` mirrors the arc to the
/// *left* (probed: an 80×50pt page — the right-routing shape the pre-fix
/// port drew is not what C emits) and `tailport=e, headport=w` takes
/// `selfTop` over the node.
#[test]
fn self_arc_routers_follow_the_port_sides() {
    let Some(dot) = oracle() else { return };
    // probed pages for the left-mirror and over-the-top routers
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

/// N-4: `removeOverlapWith` returns before `simpleScale` for fewer than two
/// nodes (adjust.c:903), so a single-node graph renders normally even with a
/// scaling `scale`.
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

/// N-6: a `viewport` that leaves the page transform unchanged renders
/// byte-identically with no viewport (probed: `viewport="262"` on a 262pt
/// drawing).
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

/// Fix round 3 (N-9): a self arc with exactly one dyna (`_`) port and one
/// defined compass port takes `selfRight` — C's `resolvePort` re-runs
/// `compassPort` with a NULL compass when `closestSide` returns NULL
/// (shapes.c:4326-4331), which resets the dyna port's side mask to 0, so the
/// dispatch never sees a phantom LEFT bit (probed: C's page equals its
/// `(n, c)` page; the pre-fix port routed `selfTop` here).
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

/// Fix round 3: C's `unrecognized()` (shapes.c:362-365) warns on stderr for a
/// compass spelling the shape does not know; stdout is unaffected and the
/// document still matches byte for byte.  (Since fix round 4 the warning line
/// itself is emitted from the init pass and asserted verbatim by
/// `port_warning_lines_use_chkport_name`.)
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

/// Fix round 3 (plain IS_BOX): `poly_port` passes `ictxtp = NULL` for
/// `box`/`rect`/`rectangle` compass ports (shapes.c:2901-2908), so the box
/// corner is exact under `-Tplain` too (probed: `tailport=n` on a box node
/// starts the spline at the node's top edge, 0.5in, not the ray-clipped
/// 0.50445in).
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

// ---------------------------------------------------------------- fix round 4

/// Runs `source` through both engines in `-Tsvg` and asserts our document is
/// byte-exact with the oracle's; when `check_stderr` is set the stderr must
/// match too (C's port warnings are once per `chkPort` call, so the counts are
/// part of the behavior).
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

/// Fix round 4 (F-1 + the round-3 item): `record_port`'s unknown-field branch
/// passes the **portname** to `compassPort` (shapes.c:3751-3753), so a
/// non-field spelling on a record node aims at the whole record box's compass
/// point (a dyna `_` becomes `resolvePort`'s closest-side center) instead of
/// silently becoming a dyna center port; and the `rv = 1` path C warns about
/// (`unrecognized`, shapes.c:362-365) is reachable from the record arm.
/// Every spelling here diverged at `fb33aa2`.
#[test]
fn record_compass_ports_match_the_reference() {
    let Some(dot) = oracle() else { return };
    // (tailport, headport, stderr carries only the scoped `unrecognized` line)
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

/// Found during the T9 baseline: a filled record/Mrecord body keeps its
/// pencolor stroke — `record_gencode` (shapes.c:3860-3925) is its own gencode
/// and never runs poly_gencode's peripheries==0 "boundary transparent" rule
/// (shapes.c:3012-3015), so the body draws `stroke="black"` (or the custom
/// pencolor). Poly shapes with no boundary (plaintext, `peripheries=0`) DO
/// take the transparent boundary when filled — pinned alongside as the
/// contrast.
#[test]
fn record_filled_keeps_its_pencolor_stroke() {
    let Some(dot) = oracle() else { return };
    for src in [
        // square record, filled: the body polygon carries the black stroke
        r#"digraph{a[pos="0,0", shape=record,style=filled,fillcolor=palegreen,label="x|y"]}"#,
        // Mrecord forces the rounded body (shapes.c:3913) — same stroke rule
        r#"digraph{a[pos="0,0", shape=Mrecord,style=filled,fillcolor=palegreen,label="<p1> x|<p2> y"]}"#,
        // explicit rounded on a plain record
        r#"digraph{a[pos="0,0", shape=record,style="rounded,filled",fillcolor=lightblue,label="x|y"]}"#,
        // a custom pencolor survives the fill
        r#"digraph{a[pos="0,0", shape=record,style=filled,pencolor=blue,fillcolor=lightgreen,label="x"]}"#,
        // unfilled records never touch the rule
        r#"digraph{a[pos="0,0", shape=record,label="x|y"]}"#,
        // the poly contrast: no boundary + filled → the boundary IS transparent
        r#"digraph{a[pos="0,0", shape=plaintext,style=filled,fillcolor=lightblue,label="x"]}"#,
        r#"digraph{a[pos="0,0", shape=box,peripheries=0,style=filled,fillcolor=lightblue,label="x"]}"#,
    ] {
        assert_port_case(&dot, src, true);
    }
}

/// Fix round 4 (F-2): C's `chkPort` (utils.c:487-505) splits the attribute at
/// the **first** colon — poly aims with the *pre*-colon name (the post-colon
/// part is ignored by `poly_port`'s non-HTML branch, shapes.c:2917), record
/// uses the pre-colon name as the field id and the post-colon part as its
/// compass, and the svg `<title>` (emit-time `\E`, gvrender_core_svg.c:385)
/// carries only the post-colon part.  Extra/empty parts follow `strchr`:
/// `n:e:x` aims north (the poly path never reads the compass part) and its
/// title carries `e:x`; `n:` aims north; `ne:` aims like `ne`; a leading `:`
/// empties the portname, so poly returns the center.  Every spelling here
/// diverged at `fb33aa2`.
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
    // a found field with an unknown compass makes C emit its *other* warning
    // ("unrecognized compass point ... ignored", shapes.c:3750-3753) — the
    // diagnostics gap documented in this round, so only the document is
    // asserted — and `zz:` shows the defined-but-unrecognized whole-box port.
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

/// Fix round 4 (F-2/F-5): the two places a port name surfaces in bytes.
/// The svg `<title>` is emit-time `\E` (`strdup_and_subst_obj` with the
/// post-colon names, `has_tp` only when non-empty), while an edge **label**'s
/// `\E` is expanded when `common_init_edge` makes the label — *before* the
/// ports are read (utils.c:519 vs 556/564) — so `ED_tail_port(e).name` is
/// still NULL there and the label never carries the ports.  (Probed:
/// `tailport="n:e" headport="s:w" label="\E"` → title `a:e->b:w`, label
/// `a->b`.)  Diverged at `fb33aa2` (title `a:n:e->b:s:w`, label too).
#[test]
fn edge_title_and_label_e_follow_chkport() {
    let Some(dot) = oracle() else { return };
    let source = "digraph{a [pos=\"0,0\"]; b [pos=\"100,0\"]; a -> b [tailport=\"n:e\", headport=\"s:w\", label=\"\\E\"]}";
    assert_port_case(&dot, source, true);
    // and the exact bytes the two substitutions produce
    let ours = run_dot(&["-Knop1", "-Tsvg"], source.as_bytes());
    let doc = String::from_utf8_lossy(&ours.stdout);
    assert!(doc.contains("<title>a:e&#45;&gt;b:w</title>"), "{doc}");
    assert!(
        doc.contains("font-size=\"14.00\">a&#45;&gt;b</text>"),
        "{doc}"
    );
}

/// Fix round 4 (F-1/F-2/F-5): the warning line's value is `chkPort`'s
/// **pre-colon** portname (utils.c:489-505), the line fires per port (tail
/// and head separately, in edge order), and it fires from the poly path and —
/// once F-1 is fixed — the record path alike:
/// `Warning: node <name>, port <value> unrecognized` (shapes.c:362-365).
#[test]
fn port_warning_lines_use_chkport_name() {
    let Some(dot) = oracle() else { return };
    // (source, C's exact stderr)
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
        // a recognized compass on a portless graph warns nothing (the value
        // is quoted: an unquoted `n:e` is a lexer syntax error in C and here)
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

/// Fix round 4 (F-3): `selfRight`'s `case 32: case 65:` flip (splines.c:1005)
/// — on exact box corners (`tailport=ne, headport=n` and `tailport=s,
/// headport=se` share a y) C reverses the arc's vertical direction.  Probed:
/// C's nop1 page is 1.25×0.59988 with the arc leaving upward, the port had
/// 0.59375 with the arc leaving downward.  Both ordered pairs diverged at
/// `fb33aa2` in both renderers.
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

// ---------------------------------------------------------------- fix round 5

/// Runs `source` through both engines in `-Tsvg` and `-Tplain` and asserts
/// our bytes match the oracle's on the given formats (`plain` is skipped for
/// the labels whose decoded text is "clean": C's `canon` then returns the
/// freed buffer and its `-Tplain` bytes change from run to run — the I-4/N-7
/// gap documented in `render/plain.rs`).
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

/// Fix round 5: the node-label object escapes.  For a node,
/// `strdup_and_subst_obj0`'s `t_str`/`h_str`/`l_str` keep their literal
/// two-character defaults (labels.c:296-321) — only `AGEDGE` assigns real
/// values — so `\T`/`\H`/`\L` collapse to the bare letter through
/// `make_simple_label`'s default arm (labels.c:85-88), `\G` is the graph's
/// own name (`%1` for the anonymous root), `\E` is empty (`isEdge` false),
/// `\\` collapses to one backslash, and an unknown `\x` to `x`.  Every case
/// diverged at `7863b9e` (the port substituted the node name for
/// `\T`/`\H`/`\L`, dropped `\G`, and lost `\\` entirely).
#[test]
fn node_label_escapes_match_the_reference() {
    let Some(dot) = oracle() else { return };
    // (label, plain output deterministic? — false exactly when the decoded
    // text is bare word characters, where C's `canon` hands back the freed
    // buffer)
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
    // and the exact collapsed texts the svg device must print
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

/// Fix round 5: the edge-label object escapes — where C substitutes
/// *differently* than for nodes: `\T`/`\H` become the endpoint names,
/// `\N`/`\L` keep their literal defaults and collapse to `N`/`L` (labels.c
/// only assigns `n_str`/`l_str` for AGRAPH/AGNODE/AGEDGE as shown; `ED_label`
/// is still NULL when the edge label is made), `\G` is the root graph name,
/// and `\\` collapses to one backslash.  `x\Ty`'s decoded text `xay` is a
/// bare word, so its `-Tplain` bytes are C's freed-buffer garbage.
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

/// Fix round 5: substitution applies to record **field** labels
/// (shapes.c:3444, `make_label(n, text, lbl->html, false, …)`) while the root
/// record label stays raw (labels.c:143-149) — so `x\Ty` on a record renders
/// `xTy`, `a\\b|c` is one field whose text collapses to `a\b`, and `\|` still
/// escapes the field separator.  The port had this inverted (root
/// substituted, fields not) and its record `ISCTRL` wrongly treated `\\` as a
/// control escape.  All cases diverged at `7863b9e`.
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

/// Fix round 5: `record_port`'s found-field branch warns with C's second
/// diagnostic (shapes.c:3747-3750) when the compass part is rejected —
/// `node <n>, port <p>, unrecognized compass point '<c>' - ignored` — while
/// the port itself still lands on the field box center (stdout byte-exact).
/// The same warning fires for a recognized HTML-table cell port
/// (shapes.c:2893-2896).  Both diverged at `7863b9e` (silence).
#[test]
fn record_bad_compass_warns_and_matches() {
    let Some(dot) = oracle() else { return };
    let record = r#"shape=record, label="{<f>p|<g>q}""#;
    // (source, C's exact stderr)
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
            // a recognized compass on a recognized field stays silent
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
    // the HTML-cell variant: `table:r2:zz` — the cell is found, the compass
    // part is not, and C emits the same diagnostic.  Only the warning is
    // pinned here: the *geometry* of an html cell port (C anchors the spline
    // at the cell box, htmltable.c:918-934) is a pre-existing gap in this
    // port, so the documents differ after the first spline point.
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

/// T8 (C4): the map-data anchors — node/graph URL+tooltip (initObjMapData,
/// emit.c:320-361) and the html table/cell anchors (initAnchor, htmltable.c
/// :381-443) — byte-exact against the reference.  The second half pins the
/// object-state family the html anchor machinery inherits from: the
/// edge-headlabel table's own anchor id (`edge<AGSEQ>_<n>` from the
/// process-global counter), the tooltip's fallback to the OWNING object's
/// main label (initMapData's `obj->label` — absent for a label-less edge, so
/// no `xlink:title`), the cell/table href/target/title-only doAnchor
/// predicates (an ID alone never anchors), the table border surviving a
/// non-firing cell initAnchor (htmltable.c:660's endAnchor appends), the
/// whole-edge anchor wrapping only the spline (emit_end_edge closes it
/// before the labels, emit.c:2937-2953), the part anchors
/// (`<id>-headlabel`, emit_edge_label emit.c:2885-2931), and the empty
/// anchor an INVISIBLE table still emits (initAnchor runs before the
/// invisible check, htmltable.c:543-549).
#[test]
fn svg_anchors_match_the_reference() {
    let Some(dot) = oracle() else { return };
    for src in [
        "digraph{a [href=\"u\"]}",
        "digraph{a [href=\"u\" target=\"tg\"]}",
        "digraph{a [tooltip=\"tt\"]}",
        "digraph{a [label=<<TABLE HREF=\"u\"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>]}",
        "digraph G {href=\"gu\"; a [label=<<TABLE HREF=\"u\"><TR><TD ID=\"c1\" HREF=\"cu\">x</TD></TR></TABLE>>]}",
        // the headlabel table anchors with the edge's id and NO tooltip (the
        // edge has no main label); the node-level anchor wraps shape+label
        "digraph { a [URL=\"http://x\"]; a -> b [headlabel=<<TABLE HREF=\"y\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>] }",
        // the cell's TITLE anchors on the inherited node URL (initMapData
        // only replaces obj->url from a non-empty own href)
        "digraph { a [URL=\"http://x\", label=<<TABLE><TR><TD TITLE=\"t\">hi</TD></TR></TABLE>>]; }",
        // the whole-edge anchor wraps only the spline; the label draws after
        // end_anchor
        "digraph { a -> b [URL=\"http://e\", label=\"x\"]; }",
        // a cell with only an ID never anchors — and never strips the table
        // border drawn before it
        "digraph { a [label=<<TABLE BORDER=\"1\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>]; }",
        // headURL wraps the head label in `<id>-headlabel`; the table's own
        // anchor nests inside it
        "digraph { a -> b [headlabel=<<TABLE HREF=\"y\"><TR><TD ID=\"c1\">hi</TD></TR></TABLE>>, headURL=\"http://h\"]; }",
        // an invisible table with an HREF still opens+closes its anchor
        "digraph { a [label=<<TABLE STYLE=\"invis\" HREF=\"y\"><TR><TD>hi</TD></TR></TABLE>>]; }",
        // the process-global counter never resets between objects:
        // node1_0 then node2_1
        "digraph { a [label=<<TABLE HREF=\"u1\"><TR><TD>x</TD></TR></TABLE>>]; b [label=<<TABLE HREF=\"u2\"><TR><TD>y</TD></TR></TABLE>>]; }",
        // a GRAPH's html table label anchors as graph0_0, and the label text
        // make_html_label replaced with `<TABLE>` (htmltable.c:1940-1943) is
        // what the tooltip falls back to
        "digraph G {label=<<TABLE HREF=\"gu\"><TR><TD>gl</TD></TR></TABLE>>; a;}",
        // allocObj (htmltable.c:682-714) copies url/tooltip/target/
        // explicit_tooltip into the html draw's own obj — a nested anchored
        // element INHERITS the anchored ancestor's effective url (here the
        // inner table's anchor carries href="outer")
        "digraph { a [label=<<TABLE HREF=\"outer\"><TR><TD><TABLE TITLE=\"inner\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        // ...and its explicit_tooltip: the inner table (TARGET only) fires
        // on the inherited flag and inherits the outer's tooltip, NOT the
        // object label (the fresh obj's NULL label makes initMapData's
        // `else if (obj->label)` unreachable inside the draw)
        "digraph { a [label=<<TABLE TITLE=\"ot\"><TR><TD><TABLE TARGET=\"t\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        // three-level chain: url/target inherit down, tooltips inherit
        // (falling back at the ROOT to the object-level tooltip value, the
        // literal `<TABLE>`), and a table with no doAnchor attribute never
        // anchors
        "digraph { a [label=<<TABLE HREF=\"u\"><TR><TD><TABLE TARGET=\"t\"><TR><TD><TABLE TARGET=\"t2\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE></TD></TR></TABLE>>]; }",
        // the object's tooltip attribute anchors the node itself and enters
        // the html draw through allocObj's copy (initObjMapData resolves
        // tooltip-attr-else-label before it)
        "digraph { a [tooltip=\"nt\", label=<<TABLE TITLE=\"ot\"><TR><TD><TABLE TARGET=\"t\"><TR><TD>x</TD></TR></TABLE></TD></TR></TABLE>>]; }",
        // getObjId + initMapData run the explicit `id` attribute through
        // strdup_and_subst_obj (escBackslash=1, labels.c:394): `\\` collapses
        // to `\`, `\N` becomes the node name — in BOTH the node group id and
        // the `<g id="a_...">` anchor wrapper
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

/// DEV-013: the emit walk's draw-time diagnostics reach every writer.
///
/// gvRenderJobs always runs emit_graph/emit_page; only the device's callbacks
/// differ, so the unknown-color notice, parseSegs' messages and their
/// continuations land on stderr for -Tdot/-Tgv/-Tcanon/-Tplain exactly as for
/// -Tsvg, and a malformed color list exits 1 everywhere.  The walk order also
/// matters: the background precedes the graph label, clusters precede nodes,
/// and nodes/edges follow the breadth-first walk.
#[test]
fn draw_diagnostics_reach_every_writer() {
    let Some(dot) = oracle() else { return };
    let sources = [
        // a malformed fill list on a filled node / a striped cluster
        "digraph { a [style=filled, fillcolor=\"red;x:blue\"]; }",
        "digraph { subgraph cluster_x { style=striped; fillcolor=\"red;x:blue\"; c } }",
        // the valid forms stay silent
        "digraph { a [style=filled, fillcolor=\"red;0.5:blue\"]; }",
        "digraph { subgraph cluster_x { style=filled; fillcolor=\"red;0.5:blue\"; c } }",
        // unknown names: node, edge, cluster, background
        "digraph { a [style=filled, fillcolor=nosuchcolor]; }",
        "digraph { a -> b [color=nosuchcolor]; }",
        "digraph { subgraph cluster_x { color=nosuchcolor; c } }",
        "digraph { bgcolor=nosuchcolor; a }",
        // the device's knowncolors table: SVG knows transparent, the other
        // devices send it through colorxlate, which fails under this scheme
        "digraph { colorscheme=nosuchscheme; a [color=transparent] }",
        "digraph { colorscheme=nosuchscheme; a }",
        // an invisible node never resolves its colors (emit_node returns early)
        "digraph { a [style=invis, color=nosuchcolor] }",
        // the edge multicolor branch: only a color with BOTH separators goes
        // through parseSegs, and a failure keeps the parallel draw
        "digraph { a -> b [color=\"red;x:blue\"]; }",
        "digraph { a -> b [color=\"red;0.5:blue\"]; }",
        "digraph { a -> b [color=\"red:blue\"]; }",
        // a failed multicolor keeps the raw colon count for the offset draw
        "digraph { a -> b [color=\"red;x:blue\"]; c [style=filled, fillcolor=nosuchcolor] }",
        // the background's transparent pen resolves before any object color
        "digraph { bgcolor=nosuchbg; a [color=nosuchnode] }",
        // the striped box painter (stripedBox, emit.c:595-641)
        "digraph { a [shape=box, style=striped, fillcolor=\"red:blue\"]; }",
        "digraph { a [shape=box, style=striped, fillcolor=\"red;0.3:blue;0.3:green\"]; }",
        "digraph { a [shape=box, style=striped, fillcolor=\"red;x:blue\"]; }",
        // gvrender_set_style's unsupported-style notices (warn and ignore)
        "digraph { a [style=striped]; }",
        "digraph { a -> b [style=rounded]; }",
        "digraph { a [style=weird]; }",
        "digraph { a [shape=box, style=wedged]; }",
        // gradient list diagnostics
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

/// emit_view lays the clusters down before it walks the nodes and edges
/// (emit.c:3513-3515), so every cluster's style, color and label notices
/// precede the objects'.  `nop_init_graphs` registers the clusters the same
/// way, so `-Knop1` orders them identically; the striped painter's parseSegs
/// notice and its `in cluster` continuation ride the same phase.
#[test]
fn cluster_draw_diagnostics_precede_objects() {
    let Some(dot) = oracle() else { return };
    let sources = [
        // gvrender_set_style, then the node's pen
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; style=\"zzz,filled\"; fillcolor=red; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; color=nosuchcolor] }",
        // outer cluster, nested cluster, then the node: parent before child
        "digraph { subgraph cluster_o { bb=\"0,0,100,50\"; style=zzz; color=nosuch1; subgraph cluster_i { bb=\"0,0,40,20\"; fillcolor=nosuch2; label=\"x\"; i [pos=\"10,10!\"] }; o [pos=\"50,10!\"] }; n [pos=\"90,10!\"; fillcolor=nosuch3] }",
        // stripedBox's parseSegs error and the `in cluster` continuation
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; style=striped; fillcolor=\"red;x:blue\"; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; color=nosuchcolor] }",
        // the label's pen (emit.c:1892) resolves in the same phase
        "digraph { subgraph cluster_x { bb=\"0,0,100,50\"; label=\"L\"; fontcolor=nosuch4; c [pos=\"10,10!\"] }; d [pos=\"40,10!\"; fillcolor=nosuch5; style=filled] }",
        // ... and so do an html label's table colors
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

/// The arrow-name grammar's notice is a ROUTING-time diagnostic in C
/// (arrow_flags inside arrow_clip, splines.c:79; user_spline, neatoinit.c:278),
/// so it precedes every render-time one - a cluster's or node's style and
/// color notices included.  It fires once per routed edge (and not at all
/// where the engine routes nothing, e.g. patchwork or a failed nop), which
/// the render walk no longer re-reports.
#[test]
fn arrow_name_notice_precedes_render_diagnostics() {
    let Some(dot) = oracle() else { return };
    let sources = [
        // the notice, then a striped node's style and color notices
        "digraph{n0[style=striped,color=\"red;0.5:green;0.3:blue\"]; n0->n1[arrowhead=zzz]}",
        // a plain unknown name: one notice per routed edge, none elsewhere
        "digraph{a->b[arrowhead=zzz]}",
        // nop2's user_spline notice, then the pos warning, then the clip's
        "digraph{a[pos=\"0,0!\"];b[pos=\"72,0!\"];a->b[arrowhead=zzz;pos=\"e,72,0 0,0 72,0\"]}",
    ];
    for engine in [
        "-Kdot", "-Kneato", "-Kfdp", "-Kcirco", "-Ktwopi", "-Kosage", "-Kpatchwork", "-Knop1",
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

/// `style=wedged` fills an ellipse with one `ellipticWedge` path per color
/// segment (emit.c:549-590, ellipse.c:190-283): the Maisonobe cubic
/// approximation of each arc, drawn at THIN_LINE with a plain fill, then the
/// outline unfilled.  The bit only survives `checkStyle` on an ellipse
/// (shapes.c:503-513), the `multicolor` test is a plain `strchr` for ':'
/// (shapes.c:2917), and a `point` keeps its own painter (shapes.c:3232-3318),
/// which fills with the raw list and never wedges.
#[test]
fn wedged_ellipse_draws() {
    let Some(dot) = oracle() else { return };
    let sources = [
        // two, three and four wedges, with and without explicit fractions
        "digraph{a[style=wedged,fillcolor=\"red:blue\"]}",
        "digraph{a[style=wedged,fillcolor=\"red;0.3:blue;0.3:green\"]}",
        "digraph{a[style=wedged,fillcolor=\"red:blue:green:yellow\"]}",
        // peripheries=0 forces one transparent outline; the second periphery
        // of a doublecircle draws unfilled
        "digraph{a[style=wedged;peripheries=0;fillcolor=\"green:yellow\"]; b[shape=doublecircle;style=wedged;fillcolor=\"red:blue\"]}",
        // parseSegs' error continuation (\`in node\`) and its warning form
        "digraph{a[shape=circle,style=wedged,fillcolor=\"red;x:blue\"]}",
        "digraph{a[style=wedged,fillcolor=\"red;0.5:blue;0.5\"]}",
        // the word only strips on an ellipse; a point fills with the raw list
        "digraph{a[shape=hexagon,style=wedged,fillcolor=\"red:blue\"]; b[shape=point,style=wedged,fillcolor=\"red:blue\"]}",
        // without a ':' nothing wedges: the ellipse keeps the job's fill,
        // which emit_background left at the canvas color
        "digraph{bgcolor=lightyellow; a[style=wedged]}",
        "digraph{a[style=wedged]; b[style=filled,fillcolor=blue]; c[style=wedged]}",
        // a wide ellipse needs more segments (the b/a ratio picks the
        // coefficient table)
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

/// `style=tapered` replaces the spline with one filled `taper()` polygon
/// (taper.c:187-311): the curve is flattened into 20 samples per cubic, each
/// gets a half-width from the `dir`-selected profile, and the two offsets
/// plus the miter/bevel corners close the shape.  Only the first Bézier is
/// tapered, its arrows are drawn afterwards, and the fill is the edge's own
/// pen colour (the raw `:` list included) with a transparent outline.
#[test]
fn tapered_edge_draws() {
    let Some(dot) = oracle() else { return };
    let sources = [
        // the default profile, and the four `dir` spellings
        "digraph{a->b[style=tapered]}",
        "digraph{a->b[style=tapered;dir=both]}",
        "digraph{a->b[style=tapered;dir=back]}",
        // undirected: `nonefunc`'s constant width
        "graph{a--b[style=tapered]}",
        // a bent spline (two Béziers) tapers only the first
        "digraph{a->b->c; a->c[style=tapered]}",
        // the raw colour list is printed verbatim; fillcolor feeds the arrow
        "digraph{a->b[style=tapered;color=\"red:blue\"]}",
        "digraph{a->b[style=tapered,bold;penwidth=3;color=green;fillcolor=yellow]}",
        // a self loop, and the dash patterns riding the filled outline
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

/// `gvusershape.c`'s size parsers + `gvrender_usershape` on the svg
/// device, and `bind_shape`'s shapefile rewrite.  The image files are
/// synthesised here so the pin does not depend on any corpus asset; the
/// reference and the port see the same absolute paths.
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

    // PNG 32x16 (IHDR at offset 16, big endian)
    let mut png = vec![0u8; 33];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[16..20].copy_from_slice(&32u32.to_be_bytes());
    png[20..24].copy_from_slice(&16u32.to_be_bytes());
    let png = write("a.png", &png);

    // GIF 40x30 (logical screen descriptor, little endian)
    let mut gif = vec![0u8; 30];
    gif[..6].copy_from_slice(b"GIF89a");
    gif[6..8].copy_from_slice(&40u16.to_le_bytes());
    gif[8..10].copy_from_slice(&30u16.to_le_bytes());
    let gif = write("a.gif", &gif);

    // BMP 50x60 (C's odd msw<<16|lsw pair)
    let mut bmp = vec![0u8; 32];
    bmp[..2].copy_from_slice(b"BM");
    bmp[18..20].copy_from_slice(&50u16.to_le_bytes());
    bmp[22..24].copy_from_slice(&60u16.to_le_bytes());
    let bmp = write("a.bmp", &bmp);

    // JPEG 70x80 (SOF0 after one skipped segment)
    let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00];
    jpg.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
    jpg.extend_from_slice(&80u16.to_be_bytes());
    jpg.extend_from_slice(&70u16.to_be_bytes());
    jpg.extend_from_slice(&[0u8; 12]);
    let jpg = write("a.jpg", &jpg);

    // a JPEG whose marker chain runs off the end -> "Parsing of ... failed"
    let mut badjpg = vec![0xff, 0xd8, 0xff];
    badjpg.extend_from_slice(&[0xff; 17]);
    let badjpg = write("bad.jpg", &badjpg);

    // SVG with width/height, one with viewBox only, one with units
    let svg = write(
        "a.svg",
        b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"20\"><rect/></svg>\n",
    );
    let svgb = write(
        "v.svg",
        b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 33 44\"><rect/></svg>\n",
    );
    let svgu = write(
        "u.svg",
        b"<?xml version=\"1.0\"?>\n<svg width=\"1in\" height=\"0.5in\"><rect/></svg>\n",
    );

    // WEBP 15x16 (RIFF container, VP8 chunk) — no loadimage plugin
    let mut webp = vec![0u8; 40];
    webp[..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    webp[26..28].copy_from_slice(&15u16.to_le_bytes());
    webp[28..30].copy_from_slice(&16u16.to_le_bytes());
    let webp = write("a.webp", &webp);

    // ICO 24x25, PDF MediaBox, PS BoundingBox, an EPS magic, a plain text file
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
        // the six recognised types through the svg device
        format!("digraph{{ a [image=\"{png}\"]; }}"),
        format!("digraph{{ a [image=\"{gif}\"]; }}"),
        format!("digraph{{ a [image=\"{jpg}\"]; }}"),
        format!("digraph{{ a [image=\"{svg}\"]; }}"),
        format!("digraph{{ a [image=\"{svgb}\"]; }}"),
        format!("digraph{{ a [image=\"{svgu}\"]; }}"),
        // no svg plugin: the warning, and no <image>
        format!("digraph{{ a [image=\"{bmp}\"]; }}"),
        format!("digraph{{ a [image=\"{webp}\"]; }}"),
        format!("digraph{{ a [image=\"{ico}\"]; }}"),
        format!("digraph{{ a [image=\"{pdf}\"]; }}"),
        format!("digraph{{ a [image=\"{ps}\"]; }}"),
        format!("digraph{{ a [image=\"{eps}\"]; }}"),
        // a broken JPEG warns while the size parsers run
        format!("digraph{{ a [image=\"{badjpg}\"]; }}"),
        // a non-image and a missing file
        format!("digraph{{ a [image=\"{txt}\"]; }}"),
        "digraph{ a [image=\"/nope/x.png\"]; }".to_string(),
        "digraph{ a [image=\"\"]; }".to_string(),
        // shape=custom's shapefile, and bind_shape's rewrite of every other
        // shape name
        format!("digraph{{ a [shape=custom, shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=box, shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=record, label=\"x|y\", shapefile=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=point, image=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=record, label=\"x|y\", image=\"{gif}\"]; }}"),
        format!("digraph{{ a [shape=foo, image=\"{gif}\"]; }}"),
        // imagescale / imagepos
        format!("digraph{{ a [image=\"{gif}\", imagescale=true, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagescale=width, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagescale=both, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagepos=bl, width=3, height=2]; }}"),
        format!("digraph{{ a [image=\"{gif}\", imagepos=tr, width=3, height=2]; }}"),
        // dpi moves the draw size (72 by default) away from the layout's 96
        format!("graph [dpi=150]; digraph{{ a [image=\"{png}\"]; }}"),
        // rotation takes the image writer's swapped branch
        format!("digraph{{ rotate=90; a [image=\"{png}\"]; }}"),
        // the nop pipeline sizes and draws too
        format!("digraph{{ a [pos=\"10,10!\", image=\"{gif}\"]; b [pos=\"100,100!\"]; a->b; }}"),
        // several nodes, and a cluster
        format!("digraph{{ subgraph cluster_x {{ a [image=\"{gif}\"]; }} b [image=\"{gif}\"]; a->b [label=\"e\"]; }}"),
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
        // the inline page is the svg page minus the four standalone pieces
        let full = run_dot(&["-Kdot", "-Tsvg"], src.as_bytes());
        let inline = run_dot(&["-Kdot", "-Tsvg_inline"], src.as_bytes());
        let full = String::from_utf8_lossy(&full.stdout).to_string();
        let inline = String::from_utf8_lossy(&inline.stdout).to_string();
        assert!(!inline.contains("<?xml version"), "{src}");
        assert!(!inline.contains("<!DOCTYPE svg"), "{src}");
        assert!(!inline.contains("xmlns=\"http://www.w3.org/2000/svg\""), "{src}");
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
