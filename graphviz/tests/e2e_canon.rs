//! End-to-end `dot` CLI tests for the M0 pipeline: read (files or stdin, raw
//! bytes) → Latin-1 projection → `parse_dot` → `-G`/`-N`/`-E` injection →
//! canonical write (`-Tcanon`/`-Tdot`/`-Tgv`).
//!
//! Every user-visible expectation here was probed on the reference binary
//! (`cross-validate/ref-root/bin/dot`, graphviz 16.1.0):
//! * `-Tcanon` sets `LAYOUT_NOT_REQUIRED` (gvcjob.h:77), so its output is the
//!   parsed graph and nothing else — this is the one format M0 reproduces
//!   byte-exactly;
//! * `-Tdot`/`-Tgv` go through the same `agwrite` (gvrender_core_dot.c:470)
//!   after layout, so M0's canon-shaped output for them is a documented
//!   deviation until the layout engine lands (Task 12);
//! * errors, exit codes and the `-G`/`-N`/`-E` (`fixed`) semantics are pinned
//!   against `lib/common/input.c` and the observed reference behavior.
//!
//! Tests comparing against the reference binary skip with a notice when it is
//! absent; the pinned-literal tests always run.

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

fn corpus_files() -> Option<Vec<PathBuf>> {
    let list = under_cross_validate(&["corpus.list"])?;
    let body = std::fs::read_to_string(list).ok()?;
    Some(
        body.lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|rel| under_cross_validate(&[rel]))
            .collect(),
    )
}

/// Runs our `dot` with `args`, feeding `stdin` bytes.
fn run_dot(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn our dot");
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
    child.wait_with_output().expect("wait for our dot")
}

/// Runs the reference `dot` the same way.
fn run_ref(dot: &Path, args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = Command::new(dot)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn reference dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(stdin)
        .or_else(|e| {
            // mirror run_dot: a reference run that exits before reading stdin
            // (e.g. `-V`) must not flake on the broken pipe
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                Ok(())
            } else {
                Err(e)
            }
        })
        .expect("write stdin");
    child.wait_with_output().expect("wait for reference dot")
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().expect("exit code")
}

// ------------------------------------------------------- pinned pipelines

#[test]
fn canon_of_a_digraph_is_the_parsed_graph() {
    // Probed: `printf 'digraph{a->b}' | dot -Tcanon`
    let out = run_dot(&["-Tcanon"], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
    assert_eq!(out.stderr, b"");
}

#[test]
fn canon_reads_stdin_as_raw_bytes_latin1_projected() {
    // P13: the input is bytes, never UTF-8, and the writer emits each
    // Latin-1-projected character back as one byte (`write.rs`: `c as u8`).
    // Probed: `printf 'digraph{a\xffb}' | dot -Tcanon` writes the node name
    // with the raw 0xff byte.  T8 (DEV-005): the two render-path warnings C
    // prints for the non-ASCII label — htmlEntityUTF8's >4-byte notice
    // (utils.c:1218, the graph name is the unnamed root's synthesized `%1`)
    // and the text-metrics width fallback — are ported byte-exactly, so the
    // pin carries their bytes.
    let out = run_dot(&["-Tcanon"], b"digraph{a\xffb}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        out.stdout,
        b"digraph {\n\tnode [label=\"\\N\"];\n\ta\xffb;\n}\n"
    );
    assert_eq!(
        out.stderr,
        b"Warning: UTF8 codes > 4 bytes are not currently supported (graph %1) - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\nWarning: Warning: no value for width of non-ASCII character 195. Falling back to width of space character\n"
    );
}

#[test]
fn empty_input_is_silent_success() {
    // Probed: `dot -Tcanon` on an empty stream, and on a comment-only stream:
    // no output, exit 0 (`graph : /* empty */`).
    for input in [&b""[..], &b"// hi\n"[..], &b"\n"[..]] {
        let out = run_dot(&["-Tcanon"], input);
        assert_eq!(code(&out), 0, "{input:?}");
        assert_eq!(out.stdout, b"", "{input:?}");
        assert_eq!(out.stderr, b"", "{input:?}");
    }
}

#[test]
fn tdot_and_tgv_write_the_laid_out_graph() {
    // gvrender_core_dot.c:473-476: FORMAT_DOT and FORMAT_CANON both end in
    // `agwrite`, but only `-Tdot` runs the dot engine first, so its bytes
    // carry `pos`/`bb`/the spline.  `gv:dot` is an alias device with the
    // same FORMAT_DOT id (`gvrender_core_dot.c`:773), so `-Tgv` is
    // byte-identical to `-Tdot` (probed against the 16.1.0 oracle).  The
    // layout-free writer contract is pinned separately by
    // [`canon_of_a_digraph_is_the_parsed_graph`]; corpus-wide `-Tdot`
    // byte-exactness is gated by `corpus_matches_the_reference_in_every_m0_mode`.
    let laid_out = "digraph {\n\tgraph [bb=\"0,0,54,108\"];\n\tnode [label=\"\\N\"];\n\ta\t[height=0.5,\n\t\tpos=\"27,90\",\n\t\twidth=0.75];\n\tb\t[height=0.5,\n\t\tpos=\"27,18\",\n\t\twidth=0.75];\n\ta -> b\t[pos=\"e,27,36.104 27,71.697 27,64.407 27,55.726 27,47.536\"];\n}\n";
    let tdot = run_dot(&["-Tdot"], b"digraph{a->b}");
    assert_eq!(code(&tdot), 0);
    assert_eq!(
        String::from_utf8_lossy(&tdot.stdout),
        laid_out,
        "-Tdot renders the laid-out graph (T7a contract)"
    );
    let tgv = run_dot(&["-Tgv"], b"digraph{a->b}");
    assert_eq!(code(&tgv), 0, "-Tgv");
    assert_eq!(tgv.stdout, tdot.stdout, "-Tgv is a byte alias of -Tdot");
}

#[test]
fn default_format_is_dot() {
    // input.c:439-446: without `-T` the format defaults to `dot`.
    let bare = run_dot(&[], b"digraph{a->b}");
    let tdot = run_dot(&["-Tdot"], b"digraph{a->b}");
    assert_eq!(bare.stdout, tdot.stdout, "default format is dot");
    assert_eq!(code(&bare), 0);
}

// --------------------------------------------------------- format dispatch

#[test]
fn unknown_format_is_rejected_like_c() {
    // input.c:321-341: the check runs while scanning arguments, so it fires
    // before any input is read (probed: also with a closed stdin), prints to
    // stderr with no `Error: ` prefix and exits 1. The list is the reference
    // build's installed devices (`gvplugin_list(gvc, API_device, val)`).
    let out = run_dot(&["-Tbogus"], b"digraph{a->b}");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Format: \"bogus\" not recognized. Use one of: canon cmap cmapx cmapx_np dot \
         dot_json eps fig gv imap imap_np ismap json json0 pic plain plain-ext pov ps \
         ps2 svg svg_inline svgz tk vt vt-24bit vt-4up vt-6up vt-8up vt-8up2 xdot \
         xdot1.2 xdot1.4 xdot_json\n"
    );
}

#[test]
fn unknown_format_stops_at_its_argument_position() {
    // input.c:321-341: the check lives in the flag loop and `graphviz_exit(1)`s
    // immediately, so it wins over anything later on the command line (probed):
    // `-Tbogus -V` prints no version banner and exits 1, `-Tbogus -?` prints no
    // usage, `-Tbogus -q0` never warns — while `-q0 -Tbogus` warns first.
    let expected = "Format: \"bogus\" not recognized. Use one of: canon cmap cmapx cmapx_np dot dot_json eps fig gv imap imap_np ismap json json0 pic plain plain-ext pov ps ps2 svg svg_inline svgz tk vt vt-24bit vt-4up vt-6up vt-8up vt-8up2 xdot xdot1.2 xdot1.4 xdot_json\n";
    let out = run_dot(&["-Tbogus", "-V"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        expected,
        "-V not reached"
    );

    let out = run_dot(&["-Tbogus", "-?"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"", "-? not reached");
    assert_eq!(String::from_utf8_lossy(&out.stderr), expected);

    let out = run_dot(&["-Tbogus", "-q0"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        expected,
        "-q0 not reached"
    );

    let out = run_dot(&["-q0", "-Tbogus"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("Invalid parameter \"0\" for -q flag - ignored\n{expected}"),
        "the earlier -q warning still precedes the error"
    );

    // the -v banner comes from argument initialization, before the flag loop:
    // banner, then the error (probed; C's banner carries a build date, so only
    // our own line is pinned here)
    let out = run_dot(&["-v", "-Tbogus"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("dot - graphviz version 16.1.0 (20260904.0139)\n{expected}")
    );
}

#[test]
fn formats_without_an_m0_renderer_fail_loudly() {
    // Task 12's pin, updated through Task 15's merge: `svg` (Task 14) and
    // `plain` (Task 15) now render for real, so the still-stubbed `ps` is the
    // one that must report the M0 boundary instead of silently producing
    // nothing.
    let out = run_dot(&["-Tps"], b"digraph{a->b}");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"", "ps has no renderer in M0");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: output format \"ps\" is not implemented in this build \
         (implemented: canon, dot, gv, svg, svg_inline, plain, plain-ext, \
         json, json0, dot_json, xdot, xdot_json, xdot1.2, xdot1.4, cmap, \
         cmapx, cmapx_np, imap, imap_np, ismap)\n"
    );
}

// ----------------------------------------------------------- input errors

#[test]
fn missing_file_reports_and_exits_two() {
    // input.c:529: `agerrorf("%s: can't open %s: %s\n", cmdname, fn,
    // strerror(errno))`, `graphviz_errors++` and `agmaxerr` = AGERR, and
    // `main` exits MAX(rc, graphviz_errors + agerrors()) = 2 (probed).
    let out = run_dot(&["-Tcanon", "/nonexistent.gv"], b"");
    assert_eq!(code(&out), 2);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: dot: can't open /nonexistent.gv: No such file or directory\n"
    );
}

#[test]
fn unreadable_file_reports_the_errno_text() {
    // Probed: an unreadable file gives `Permission denied` (strerror), rc 2.
    // A rootly test runner would bypass the mode, so the assertion is gated on
    // the open actually having failed.
    let path = std::env::temp_dir().join("graphviz-rs-e2e-noperm.gv");
    std::fs::write(&path, b"digraph{a->b}\n").unwrap();
    let mut perm = std::fs::metadata(&path).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perm.set_mode(0o000);
    std::fs::set_permissions(&path, perm).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
        .arg(&path)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    if out.status.success() && out.stderr.is_empty() {
        eprintln!("skipping unreadable-file check: running with elevated privileges");
        return;
    }
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!(
            "Error: dot: can't open {}: Permission denied\n",
            path.display()
        )
    );
    assert_eq!(code(&out), 2);
}

#[test]
fn unreadable_stream_is_treated_as_end_of_input_like_c() {
    // C reads through `fgets` (io.c:24), so a read error is indistinguishable
    // from EOF: `dot -Tcanon /tmp` (a directory — fopen succeeds, read fails)
    // prints nothing and exits 0 (probed).
    let out = run_dot(&["-Tcanon", "/tmp"], b"");
    assert_eq!(code(&out), 0);
    assert_eq!(out.stdout, b"");
    assert_eq!(out.stderr, b"");
}

// ------------------------------------------------------------ parse errors

#[test]
fn parse_error_on_stdin_names_stdin() {
    // aagerror (scan.l): `Error: <stdin>: syntax error in line 2`, exit 1 and
    // no output (probed). The line is the one the scanner reached.
    let out = run_dot(&["-Tcanon"], b"digraph{\n");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: <stdin>: syntax error in line 2\n"
    );
}

#[test]
fn parse_error_on_a_file_names_the_file_as_given() {
    // Probed: the name is the command-line spelling, not a basename.
    let dir = std::env::temp_dir().join("graphviz-rs-e2e-bad.gv");
    std::fs::write(&dir, b"digraph{\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
        .arg(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&dir);
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("Error: {}: syntax error in line 2\n", dir.display())
    );
}

#[test]
fn a_failed_graph_does_not_stop_the_next_file() {
    // gvNextInputGraph keeps going after a failed `agconcat` (input.c:541-544):
    // probed `dot -Tcanon err1.gv good.gv` prints the error, then good.gv's
    // canon, exit 1 (the per-graph `agreseterrors` picked the error up).
    let dir = std::env::temp_dir();
    let bad = dir.join("graphviz-rs-e2e-err1.gv");
    let good = dir.join("graphviz-rs-e2e-good.gv");
    std::fs::write(&bad, b"digraph{\n").unwrap();
    std::fs::write(&good, b"digraph{a->b}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
        .arg(&bad)
        .arg(&good)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&bad);
    let _ = std::fs::remove_file(&good);
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("Error: {}: syntax error in line 2\n", bad.display())
    );
}

#[test]
fn multiple_files_concatenate_their_output() {
    // Probed: each file is its own graph and the canon outputs concatenate.
    let dir = std::env::temp_dir();
    let one = dir.join("graphviz-rs-e2e-two-a.gv");
    let two = dir.join("graphviz-rs-e2e-two-b.gv");
    std::fs::write(&one, b"digraph{a->b}\n").unwrap();
    std::fs::write(&two, b"digraph{c->d}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
        .arg(&one)
        .arg(&two)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&one);
    let _ = std::fs::remove_file(&two);
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n\
         digraph {\n\tnode [label=\"\\N\"];\n\tc -> d;\n}\n"
    );
    assert_eq!(out.stderr, b"");
}

#[test]
fn two_unopenable_files_exit_three() {
    // `graphviz_errors` counts open failures (input.c:530) and is not reset,
    // while `agerrors()` is a *level* (agerror.c:183 `return agmaxerr`), so
    // two failures give 2 + 1 = 3 (probed).
    let out = run_dot(&["-Tcanon", "/nope1", "/nope2"], b"");
    assert_eq!(code(&out), 3);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: dot: can't open /nope1: No such file or directory\n\
         Error: dot: can't open /nope2: No such file or directory\n"
    );
}

#[test]
fn an_unopenable_file_before_a_good_one_exits_one() {
    // Probed: the good graph's `agreseterrors` absorbs the open-failure level,
    // leaving `graphviz_errors` (1) + `agerrors` (0) = 1.
    let good = std::env::temp_dir().join("graphviz-rs-e2e-good2.gv");
    std::fs::write(&good, b"digraph{a->b}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon", "/nope"])
        .arg(&good)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&good);
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}

// ------------------------------------------------------------- warnings

#[test]
fn lexer_warnings_are_prefixed_and_ordered() {
    // Probed: `printf 'digraph{a 1x b}' | dot -Tcanon` prints the `chkNum`
    // warning to stderr before the graph, and keeps parsing (`1` and `x`
    // split into two nodes). `agwarningf` adds the `Warning: ` prefix; the
    // scanner names its input `<stdin>`.
    let out = run_dot(&["-Tcanon"], b"digraph{a 1x b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Warning: syntax ambiguity - badly delimited number '1x' in line 1 of <stdin> \
         splits into two tokens\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n\t1;\n\tx;\n\tb;\n}\n"
    );
}

#[test]
fn warnings_name_a_file_input_by_its_command_line_spelling() {
    // Probed: `dot -Tcanon err2.gv` → `... in line 1 of err2.gv splits ...`.
    let path = std::env::temp_dir().join("graphviz-rs-e2e-warn.gv");
    std::fs::write(&path, b"digraph{z 1q y}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
        .arg(&path)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!(
            "Warning: syntax ambiguity - badly delimited number '1q' in line 1 of {} \
             splits into two tokens\n",
            path.display()
        )
    );
}

#[test]
fn warnings_precede_a_later_parse_error() {
    // C prints warnings as the scanner raises them, so a warning from a token
    // before the error precedes it. The error itself is at end of input, where
    // C has no lexeme to quote (probed: `syntax error in line 1`, no `near`).
    let out = run_dot(&["-Tcanon"], b"digraph{a 1x b");
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Warning: syntax ambiguity - badly delimited number '1x' in line 1 of <stdin> \
         splits into two tokens\n\
         Error: <stdin>: syntax error in line 1\n"
    );
}

#[test]
fn attribute_macro_warning_has_no_trailing_newline() {
    // nomacros() (grammar.y): agwarningf("attribute macros not implemented")
    // — no `\n` in the format string, so the reference binary's stderr ends
    // mid-line (probed byte-exactly).
    let out = run_dot(&["-Tcanon"], b"digraph{node n=[color=red] a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(out.stderr, b"Warning: attribute macros not implemented");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\ta -> b;\n}\n"
    );
}

// ------------------------------------------------- -G/-N/-E injection

#[test]
fn graph_attr_defaults_landing_in_the_canon_output() {
    // input.c:283 (`global_def(rest, AGRAPH)`) → `agattr_text(NULL, AGRAPH, …)`
    // on the proto graph, copied into every graph it opens. The reference
    // binary prints it in the graph defaults block (probed).
    let out = run_dot(&["-Tcanon", "-Gsize=1,2"], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [size=\"1,2\"];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}

#[test]
fn node_and_edge_defaults_landing_in_the_canon_output() {
    // Probed: `-Ncolor=red -Estyle=bold` fill the node/edge default dicts;
    // the edge block prints even though the graph below has no edge.
    let out = run_dot(&["-Tcanon", "-Ncolor=red", "-Estyle=bold"], b"digraph{a}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\tedge [style=bold];\n\ta;\n}\n"
    );
}

#[test]
fn declaration_without_a_value_means_true() {
    // input.c:180 (`char *rhs = "true"`): `-Gfoo` declares `foo` with the
    // value `true` (probed: `graph [foo=true]`).
    let out = run_dot(&["-Tcanon", "-Gfoo"], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [foo=true];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}

#[test]
fn command_line_value_wins_over_the_file_at_the_root() {
    // grammar.c:1780: `if (!aptr->u.asym->fixed || S->g != G)` — a `fixed`
    // (command-line) default keeps its value when the *root* graph redeclares
    // it (probed: `graph[kk=9]` with `-Gkk=8` prints `kk=8`).
    let out = run_dot(&["-Tcanon", "-Gkk=8"], b"digraph{a->b; graph[kk=9]}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [kk=8];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}

#[test]
fn subgraph_defaults_are_not_fixed() {
    // grammar.c:1780 (`S->g != G`): a subgraph's own declaration wins in the
    // subgraph while the root keeps the command-line value (probed).
    let out = run_dot(&["-Tcanon", "-Gkk=8"], b"digraph{subgraph s {graph[kk=9]}}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [kk=8];\n\tnode [label=\"\\N\"];\n\tsubgraph s {\n\t\tgraph [kk=9];\n\t}\n}\n"
    );
}

#[test]
fn node_objects_keep_their_own_values() {
    // The `-N` default only fixes the *default*: a node's own attribute is
    // unaffected (probed: `a[color=blue]` with `-Ncolor=red`).
    let out = run_dot(&["-Tcanon", "-Ncolor=red"], b"digraph{a[color=blue]}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\ta\t[color=blue];\n}\n"
    );
}

#[test]
fn empty_command_line_values_print_only_when_the_file_prints_them() {
    // write.c's write_dict skips empty, unprinted defaults: `-Gx=` alone is
    // invisible (probed), while `-Gkk=` with a file-level `graph[kk=9]` keeps
    // the (empty) fixed value and the file's print flag → `kk=""` (probed).
    let out = run_dot(&["-Tcanon", "-Gx="], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );

    let out = run_dot(&["-Tcanon", "-Gkk="], b"digraph{a->b; graph[kk=9]}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [kk=\"\"];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}

// ------------------------------------------------------------ output file

/// The canon of `digraph{name}` — one small graph per input file.
fn one_node_canon(name: &str) -> Vec<u8> {
    format!("digraph {{\n\tnode [label=\"\\N\"];\n\t{name};\n}}\n").into_bytes()
}

#[test]
fn outfile_takes_the_first_graph_then_stdout_takes_over() {
    // gvdevice_close (gvdevice.c:318-330) closes `-o`'s file *and* clears
    // `job->output_filename` when the first job finalizes, so the next
    // graph's `gvdevice_initialize` falls back to stdout (gvdevice.c:142):
    // probed with 2 and 3 inputs, `-o` before and after the file list —
    // the file gets graph 1 only, stdout gets graphs 2.., rc 0.
    let inputs: Vec<_> = ["a", "c", "e"]
        .iter()
        .map(|n| {
            let p = std::env::temp_dir().join(format!("graphviz-rs-e2e-out-{n}.gv"));
            std::fs::write(&p, format!("digraph{{{n}}}\n")).unwrap();
            p
        })
        .collect();
    let out_path = std::env::temp_dir().join("graphviz-rs-e2e-out.canon");
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg(&inputs[0])
        .arg(&inputs[1])
        .arg(&inputs[2])
        .args(["-Tcanon", "-o"])
        .arg(&out_path)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let body = std::fs::read(&out_path);
    for p in inputs.iter() {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_file(&out_path);
    assert_eq!(code(&out), 0);
    assert_eq!(
        body.expect("outfile is readable"),
        one_node_canon("a"),
        "graph 1 goes to -o"
    );
    assert_eq!(
        out.stdout,
        [one_node_canon("c"), one_node_canon("e")].concat(),
        "graphs 2.. fall back to stdout"
    );
}

#[test]
fn outfile_takes_the_first_graph_that_renders() {
    // The filename is only cleared by a job that ran: a graph that failed to
    // parse consumes no job, so the next good graph is what lands in `-o`
    // (probed: error file then good file → file has the good graph, rc 1).
    let bad = std::env::temp_dir().join("graphviz-rs-e2e-out-bad.gv");
    let good = std::env::temp_dir().join("graphviz-rs-e2e-out-good.gv");
    let out_path = std::env::temp_dir().join("graphviz-rs-e2e-out2.canon");
    std::fs::write(&bad, b"digraph{\n").unwrap();
    std::fs::write(&good, b"digraph{a->b}\n").unwrap();
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon", "-o"])
        .arg(&out_path)
        .arg(&bad)
        .arg(&good)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let body = std::fs::read(&out_path);
    for p in [&bad, &good, &out_path] {
        let _ = std::fs::remove_file(p);
    }
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"", "no graph reaches stdout");
    assert_eq!(
        body.expect("outfile is readable"),
        b"digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n".to_vec()
    );
}

#[test]
fn unwritable_outfile_reports_once_per_graph() {
    // gvdevice_initialize (gvdevice.c:129-139): the open is attempted per job,
    // and the failure prints `Error: Could not open "…" for writing : <errno>`
    // each time (probed: two graphs → two messages, exit 1).
    let one = std::env::temp_dir().join("graphviz-rs-e2e-out2-a.gv");
    let two = std::env::temp_dir().join("graphviz-rs-e2e-out2-b.gv");
    std::fs::write(&one, b"digraph{a->b}\n").unwrap();
    std::fs::write(&two, b"digraph{c->d}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon", "-o", "/nonexistent-dir/out.gv"])
        .arg(&one)
        .arg(&two)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&one);
    let _ = std::fs::remove_file(&two);
    assert_eq!(code(&out), 1);
    assert_eq!(out.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: Could not open \"/nonexistent-dir/out.gv\" for writing : \
         No such file or directory\n\
         Error: Could not open \"/nonexistent-dir/out.gv\" for writing : \
         No such file or directory\n"
    );
}

// --------------------------------------------------------- verbose levels

#[test]
fn v0_disables_the_banner_like_c() {
    // args.c:92-95: `-v` sets verbose=1, and an attached *digit* replaces it
    // with `atoi` — so `-v0`/`-v0x` are verbose level 0: no banner (probed),
    // while `-v2x` still prints it.
    for arg in ["-v0", "-v0x", "-v00"] {
        let out = run_dot(&[arg, "-Tcanon"], b"digraph{a->b}");
        assert_eq!(out.stderr, b"", "{arg}");
        assert_eq!(code(&out), 0, "{arg}");
    }
    let out = run_dot(&["-v2x", "-Tcanon"], b"digraph{a->b}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "dot - graphviz version 16.1.0 (20260904.0139)\n"
    );
}

// --------------------------------------------------- documented deviations

#[test]
fn every_graph_of_an_input_renders_like_c() {
    // Task 12 landed the multi-graph resume: C's `gvNextInputGraph` keeps
    // calling `agconcat` on the same FILE*, so a file holding several graphs
    // (each ending its own root `}`) yields all of them — as long as each `}`
    // ends its line, because the scanner reads line-wise (io.c: `fgets`):
    // `digraph{a->b}\n\ndigraph{c->d}` renders twice (probed), while
    // `digraph{a->b} digraph{c->d}` renders once (the rest of the pulled line
    // is dropped — probed too). The resume mechanism and its probes now live
    // in `tests/nop_c.rs`; this pins the once-documented deviation's corner.
    let out = run_dot(&["-Tcanon"], b"digraph{a->b}\n\ndigraph{c->d}\n");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\ndigraph {\n\tnode [label=\"\\N\"];\n\tc -> d;\n}\n"
    );
}

// ---------------------------------------------------------- oracle sweeps

/// True when every line of `ours` appears in `theirs` in the same order. The
/// reference binary prints *render-path* diagnostics M0 does not produce yet
/// (font metrics, UTF-8 widths, port resolution — Tasks 12/13/14), so the
/// port's stderr is required to be an in-order subset of the reference's, not
/// byte-equal. stdout and the exit code are compared exactly.
///
/// Limitation: this walks `lines()`, so it cannot see a missing or extra
/// trailing newline (nor a warning printed without one, like nomacros'). Those
/// are covered by the byte-exact pinned tests instead.
fn stderr_is_in_order_subset(ours: &str, theirs: &str) -> bool {
    let mut expected = theirs.lines();
    for line in ours.lines() {
        if !expected.any(|l| l == line) {
            return false;
        }
    }
    true
}

#[test]
fn canon_pipeline_matches_the_reference_on_the_corpus() {
    let Some(dot) = oracle() else { return };
    let Some(files) = corpus_files() else {
        eprintln!("skipping oracle corpus check: cross-validate/corpus not found");
        return;
    };
    let mut failures = 0;
    for path in files {
        let bytes = std::fs::read(&path).expect("read corpus file");
        let mine = run_dot(&["-Tcanon"], &bytes);
        let theirs = run_ref(&dot, &["-Tcanon"], &bytes);
        let ours_err = String::from_utf8_lossy(&mine.stderr);
        let their_err = String::from_utf8_lossy(&theirs.stderr);
        if mine.stdout != theirs.stdout
            || mine.status.code() != theirs.status.code()
            || !stderr_is_in_order_subset(&ours_err, &their_err)
        {
            failures += 1;
            eprintln!(
                "MISMATCH {}: status {:?} vs {:?}, stdout {} vs {} bytes, stderr {:?} vs {:?}",
                path.display(),
                mine.status.code(),
                theirs.status.code(),
                mine.stdout.len(),
                theirs.stdout.len(),
                ours_err,
                their_err,
            );
            let a = String::from_utf8_lossy(&mine.stdout);
            let b = String::from_utf8_lossy(&theirs.stdout);
            if a != b {
                for (i, (x, y)) in a.lines().zip(b.lines()).enumerate() {
                    if x != y {
                        eprintln!("  line {}: ours {:?} vs ref {:?}", i + 1, x, y);
                        break;
                    }
                }
            }
        }
    }
    assert_eq!(
        failures, 0,
        "{failures} corpus file(s) differ from the reference"
    );
}

#[test]
fn canon_pipeline_matches_the_reference_on_probes() {
    let Some(dot) = oracle() else { return };
    let probes: &[(&[&str], &[u8])] = &[
        (&["-Tcanon"], b"digraph{a->b}"),
        (&["-Tcanon"], b"digraph{a 1x b}"),
        (&["-Tcanon"], b"graph {x [label=<<b>x</b>>]}"),
        (&["-Tcanon", "-Gsize=1,2"], b"digraph{a->b}"),
        (
            &["-Tcanon", "-Ncolor=red", "-Estyle=bold"],
            b"digraph{a->b}",
        ),
        (&["-Tcanon", "-Gkk=8"], b"digraph{a->b; graph[kk=9]}"),
        (&["-Tcanon", "-Gkk="], b"digraph{a->b; graph[kk=9]}"),
        (&["-Tcanon", "-Gfoo"], b"digraph{a->b}"),
        (&["-Tcanon", "-Nlabel=foo"], b"digraph{a->b}"),
        (&["-Tcanon", "-Nlabel=foo"], b"digraph{a[label=x]}"),
        (
            &["-Tcanon", "-Ncolor=red"],
            b"digraph{node[color=blue] a b}",
        ),
        (&["-Tcanon", "-Elabel=e1"], b"digraph{a->b}"),
        (&["-Tcanon", "-Gkk=8"], b"digraph{{graph[kk=9] a}}"),
        (&["-Tcanon"], b"strict graph{a->b;a->b}"),
        (
            &["-Tcanon"],
            b"digraph{\nsubgraph cluster_x {\n a -> b \n}\n}",
        ),
        (&["-Tcanon"], b"digraph{a->b [key=\"x\"]}"),
        (&["-Tcanon"], b"digraph{a:por -> b:n [color=red]}"),
        (&["-Tcanon"], b"digraph{1x -> 2.3.4}"),
        (&["-Tcanon"], b"digraph{-1 -> -.5 -> 1.}"),
        (&["-Tcanon"], b"digraph{a -> {b c} -> d}"),
        (
            &["-Tcanon"],
            b"digraph{node[style=filled] {rank=same; a; b}}",
        ),
        (&["-Tcanon"], b"digraph{#comment\n}"),
        (&["-Tcanon"], b"digraph{a[b] }"),
        (&["-Tcanon", "-Gkk="], b"digraph{subgraph s {graph[kk=9]}}"),
        (&["-Tcanon"], b"digraph{a 12abc b}"),
    ];
    for (args, input) in probes {
        let mine = run_dot(args, input);
        let theirs = run_ref(&dot, args, input);
        assert_eq!(mine.status.code(), theirs.status.code(), "{args:?}");
        let ours_err = String::from_utf8_lossy(&mine.stderr);
        let their_err = String::from_utf8_lossy(&theirs.stderr);
        assert!(
            stderr_is_in_order_subset(&ours_err, &their_err),
            "{args:?} stderr for {:?}: ours {ours_err:?} vs ref {their_err:?}",
            String::from_utf8_lossy(input)
        );
        assert_eq!(mine.stdout, theirs.stdout, "{args:?} for {input:?}");
    }
}
