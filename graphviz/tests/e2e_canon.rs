//! End-to-end `dot` CLI tests for the M0 pipeline: read (files or stdin, raw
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
    let list = under_cross_validate(&["corpus.list"])?;
    let body = std::fs::read_to_string(list).ok()?;
    Some(
        body.lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|rel| under_cross_validate(&[rel]))
            .collect(),
    )
}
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
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                Ok(())
            } else {
                Err(e)
            }
        })
        .expect("write stdin");
    child.wait_with_output().expect("wait for our dot")
}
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
#[test]
fn canon_of_a_digraph_is_the_parsed_graph() {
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
    let out = run_dot(&["-Tcanon"], b"digraph{a\xffb}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        out.stdout,
        b"digraph {\n\tnode [label=\"\\N\"];\n\ta\xffb;\n}\n"
    );
    assert_eq!(out.stderr, b"Warning: UTF8 codes > 4 bytes are not currently supported (graph %1) - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\nWarning: Warning: no value for width of non-ASCII character 195. Falling back to width of space character\n");
}
#[test]
fn empty_input_is_silent_success() {
    for input in [&b""[..], &b"// hi\n"[..], &b"\n"[..]] {
        let out = run_dot(&["-Tcanon"], input);
        assert_eq!(code(&out), 0, "{input:?}");
        assert_eq!(out.stdout, b"", "{input:?}");
        assert_eq!(out.stderr, b"", "{input:?}");
    }
}
#[test]
fn tdot_and_tgv_write_the_laid_out_graph() {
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
    let bare = run_dot(&[], b"digraph{a->b}");
    let tdot = run_dot(&["-Tdot"], b"digraph{a->b}");
    assert_eq!(bare.stdout, tdot.stdout, "default format is dot");
    assert_eq!(code(&bare), 0);
}
#[test]
fn unknown_format_is_rejected_like_c() {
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
    let out = run_dot(&["-v", "-Tbogus"], b"");
    assert_eq!(code(&out), 1);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("dot - graphviz version 16.1.3 (20261206.1658)\n{expected}")
    );
}
#[test]
fn formats_without_an_m0_renderer_fail_loudly() {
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
#[test]
fn missing_file_reports_and_exits_two() {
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
    let out = run_dot(&["-Tcanon", "/tmp"], b"");
    assert_eq!(code(&out), 0);
    assert_eq!(out.stdout, b"");
    assert_eq!(out.stderr, b"");
}
#[test]
fn parse_error_on_stdin_names_stdin() {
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
#[test]
fn lexer_warnings_are_prefixed_and_ordered() {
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
    let out = run_dot(&["-Tcanon"], b"digraph{node n=[color=red] a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(out.stderr, b"Warning: attribute macros not implemented");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\ta -> b;\n}\n"
    );
}
#[test]
fn graph_attr_defaults_landing_in_the_canon_output() {
    let out = run_dot(&["-Tcanon", "-Gsize=1,2"], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [size=\"1,2\"];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}
#[test]
fn node_and_edge_defaults_landing_in_the_canon_output() {
    let out = run_dot(&["-Tcanon", "-Ncolor=red", "-Estyle=bold"], b"digraph{a}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\tedge [style=bold];\n\ta;\n}\n"
    );
}
#[test]
fn declaration_without_a_value_means_true() {
    let out = run_dot(&["-Tcanon", "-Gfoo"], b"digraph{a->b}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [foo=true];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}
#[test]
fn command_line_value_wins_over_the_file_at_the_root() {
    let out = run_dot(&["-Tcanon", "-Gkk=8"], b"digraph{a->b; graph[kk=9]}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [kk=8];\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n"
    );
}
#[test]
fn subgraph_defaults_are_not_fixed() {
    let out = run_dot(&["-Tcanon", "-Gkk=8"], b"digraph{subgraph s {graph[kk=9]}}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tgraph [kk=8];\n\tnode [label=\"\\N\"];\n\tsubgraph s {\n\t\tgraph [kk=9];\n\t}\n}\n"
    );
}
#[test]
fn node_objects_keep_their_own_values() {
    let out = run_dot(&["-Tcanon", "-Ncolor=red"], b"digraph{a[color=blue]}");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [color=red,\n\t\tlabel=\"\\N\"\n\t];\n\ta\t[color=blue];\n}\n"
    );
}
#[test]
fn empty_command_line_values_print_only_when_the_file_prints_them() {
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
fn one_node_canon(name: &str) -> Vec<u8> {
    format!("digraph {{\n\tnode [label=\"\\N\"];\n\t{name};\n}}\n").into_bytes()
}
#[test]
fn outfile_takes_the_first_graph_then_stdout_takes_over() {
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
#[test]
fn v0_disables_the_banner_like_c() {
    for arg in ["-v0", "-v0x", "-v00"] {
        let out = run_dot(&[arg, "-Tcanon"], b"digraph{a->b}");
        assert_eq!(out.stderr, b"", "{arg}");
        assert_eq!(code(&out), 0, "{arg}");
    }
    let out = run_dot(&["-v2x", "-Tcanon"], b"digraph{a->b}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "dot - graphviz version 16.1.3 (20261206.1658)\n"
    );
}
#[test]
fn every_graph_of_an_input_renders_like_c() {
    let out = run_dot(&["-Tcanon"], b"digraph{a->b}\n\ndigraph{c->d}\n");
    assert_eq!(code(&out), 0);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\ndigraph {\n\tnode [label=\"\\N\"];\n\tc -> d;\n}\n"
    );
}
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
