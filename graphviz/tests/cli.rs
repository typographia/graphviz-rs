//! Tests for `dot` argument parsing: `graphviz::cli::parse_args` plus the
//! observable behavior of the `dot` binary. Flag semantics mirror upstream
//! `$GV_C/lib/common/input.c` (`dotneato_args_initialize`, `getFlagOpt`) and
//! `$GV_C/lib/common/args.c` (`gvParseArgs`); the usage text is pinned
//! byte-exactly against `dotneato_usage`.

use std::io::Write;
use std::process::{Command, Stdio};

use graphviz::cli::{Options, parse_args};

/// Builds an `argv` including `argv[0]`, like upstream's `main` convention.
fn argv(args: &[&str]) -> Vec<String> {
    std::iter::once("dot".to_string())
        .chain(args.iter().map(|a| a.to_string()))
        .collect()
}

fn parsed(args: &[&str]) -> Options {
    parse_args(&argv(args)).expect("arguments should parse")
}

/// Full upstream usage text, independently transcribed from
/// `$GV_C/lib/common/input.c`: `usageFmt` followed by the emission order of
/// `dotneato_usage` (input.c:90-96) — the three "(additional options for …)"
/// headers, then generic/neato/fdp/config item blocks. Note the upstream
/// trailing spaces on the `-O`, `-P` and `-c` lines (visible before the `\n`s).
fn expected_usage(argv0: &str) -> String {
    let template = concat!(
        "Usage: %s [-Vv?] [-(GNEA)name=val] [-(KTlso)<val>] <dot files>\n",
        "(additional options for neato)    [-x] [-n<v>]\n",
        "(additional options for fdp)      [-L(gO)] [-L(nUCT)<val>]\n",
        "(additional options for config)  [-cv]\n",
        "\n",
        " -V          - Print version and exit\n",
        " -v[n]       - Enable verbose mode at level 1, or set to the level 'n' if provided\n",
        " -Gname=val  - Set graph attribute 'name' to 'val'\n",
        " -Nname=val  - Set node attribute 'name' to 'val'\n",
        " -Ename=val  - Set edge attribute 'name' to 'val'\n",
        " -Aname=val  - Set attribute 'name' to 'val' for graph, node, and edge\n",
        " -Tv         - Set output format to 'v'\n",
        " -Kv         - Set layout engine to 'v' (overrides default based on command name)\n",
        " -lv         - Use external library 'v'\n",
        " -ofile      - Write output to 'file'\n",
        " -O          - Automatically generate an output filename based on the input filename with a .'format' appended. (Causes all -ofile options to be ignored.) \n",
        " -P          - Internally generate a graph of the current plugins. \n",
        " -q[l]       - Set level of message suppression (=1)\n",
        " -s[v]       - Scale input by 'v' (=72)\n",
        " -y          - Invert y coordinate in output\n",
        "\n",
        " -n[v]       - No layout mode 'v' (=1)\n",
        " -x          - Reduce graph\n",
        "\n",
        " -Lg         - Don't use grid\n",
        " -LO         - Use old attractive force\n",
        " -Lm<l>      - Set m-limit to l\n",
        " -Ln<i>      - Set number of iterations to i\n",
        " -LU<i>      - Set unscaled factor to i\n",
        " -LC<v>      - Set overlap expansion factor to v\n",
        " -LT[*]<v>   - Set temperature (temperature factor) to v\n",
        "\n",
        " -c          - Configure plugins (Writes $prefix/lib/graphviz/config \n",
        "               with available plugin information.  Needs write privilege.)\n",
        " -?          - Print usage and exit\n",
    );
    template.replacen("%s", argv0, 1)
}

fn run_dot(args: &[&str]) -> (String, String, Option<i32>) {
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code(),
    )
}

// ---------------------------------------------------------------- defaults

#[test]
fn defaults_match_upstream() {
    let o = parsed(&[]);
    assert_eq!(o.format, "dot", "upstream defaults to -Tdot");
    assert_eq!(o.engine, None, "upstream falls back to the command name");
    assert_eq!(o.graph_attrs, Vec::<(String, String)>::new());
    assert_eq!(o.node_attrs, Vec::<(String, String)>::new());
    assert_eq!(o.edge_attrs, Vec::<(String, String)>::new());
    assert_eq!(o.no_layout, 0);
    assert_eq!(o.outfile, None);
    assert_eq!(o.files, Vec::<String>::new());
    assert!(!o.verbose);
}

// ------------------------------------------------------------- brief cases

#[test]
fn format_attached() {
    assert_eq!(parsed(&["-Tsvg"]).format, "svg");
}

#[test]
fn format_detached_consumes_next_argument() {
    let o = parsed(&["-T", "canon", "f.gv"]);
    assert_eq!(o.format, "canon");
    assert_eq!(o.files, ["f.gv".to_string()]);
}

#[test]
fn engine_flag() {
    assert_eq!(parsed(&["-Kneato"]).engine.as_deref(), Some("neato"));
}

#[test]
fn graph_attr_with_value() {
    assert_eq!(
        parsed(&["-Gsize=1,2"]).graph_attrs,
        [("size".to_string(), "1,2".to_string())]
    );
}

#[test]
fn graph_attr_without_value_records_empty() {
    assert_eq!(
        parsed(&["-Gdpi"]).graph_attrs,
        [("dpi".to_string(), "".to_string())]
    );
}

#[test]
fn node_and_edge_attrs() {
    let o = parsed(&["-Nlabel=x", "-Ecolor=red"]);
    assert_eq!(o.node_attrs, [("label".to_string(), "x".to_string())]);
    assert_eq!(o.edge_attrs, [("color".to_string(), "red".to_string())]);
}

#[test]
fn no_layout_digit() {
    assert_eq!(parsed(&["-n2"]).no_layout, 2);
}

#[test]
fn no_layout_bare_is_one() {
    assert_eq!(parsed(&["-n"]).no_layout, 1);
}

#[test]
fn outfile_attached() {
    assert_eq!(parsed(&["-oout.svg"]).outfile.as_deref(), Some("out.svg"));
}

#[test]
fn outfile_detached() {
    assert_eq!(
        parsed(&["-o", "out.svg"]).outfile.as_deref(),
        Some("out.svg")
    );
}

#[test]
fn double_dash_ends_options() {
    let o = parsed(&["--", "-V", "--version", "x.gv"]);
    assert_eq!(
        o.files,
        [
            "-V".to_string(),
            "--version".to_string(),
            "x.gv".to_string()
        ]
    );
    assert_eq!(o.format, "dot", "nothing after -- is parsed as a flag");
}

#[test]
fn files_aggregate_in_order() {
    let o = parsed(&["a.gv", "-Tsvg", "b.gv", "-o", "out", "c.gv"]);
    assert_eq!(
        o.files,
        ["a.gv".to_string(), "b.gv".to_string(), "c.gv".to_string()]
    );
    assert_eq!(o.format, "svg");
    assert_eq!(o.outfile.as_deref(), Some("out"));
}

#[test]
fn unknown_option_reports_usage() {
    let err = parse_args(&argv(&["-Z"])).unwrap_err();
    // The brief gates on the `Usage:` prefix being part of the text.
    assert!(err.contains("Usage: "), "{err}");
    assert_eq!(
        err,
        format!(
            "Error: dot: option -Z unrecognized\n\n{}",
            expected_usage("dot")
        ),
        "{err}"
    );
}

#[test]
fn bundled_short_flags() {
    let o = parsed(&["-vy"]);
    assert!(o.verbose);
}

#[test]
fn verbose_with_level() {
    assert!(parsed(&["-v2"]).verbose);
}

// ------------------------------------------------- upstream error messages

#[test]
fn missing_format_argument() {
    let err = parse_args(&argv(&["-T"])).unwrap_err();
    assert!(err.starts_with("Missing argument for -T flag\n"), "{err}");
    assert!(err.contains("Usage: dot "), "{err}");
}

#[test]
fn missing_graph_argument() {
    let err = parse_args(&argv(&["-G"])).unwrap_err();
    assert!(err.starts_with("Missing argument for -G flag\n"), "{err}");
    assert!(err.contains("Usage: dot "), "{err}");
}

#[test]
fn dash_dash_is_not_a_flag_value() {
    let err = parse_args(&argv(&["-T", "--", "x.gv"])).unwrap_err();
    assert!(err.starts_with("Missing argument for -T flag\n"), "{err}");
}

#[test]
fn dash_prefixed_next_argument_is_not_a_value() {
    let err = parse_args(&argv(&["-o", "-V"])).unwrap_err();
    assert!(err.starts_with("Missing argument for -o flag\n"), "{err}");
}

#[test]
fn no_layout_zero_is_rejected_like_upstream() {
    // lib/common/args.c:49-59: atoi(...) <= 0 is rejected.
    let err = parse_args(&argv(&["-n0"])).unwrap_err();
    assert!(
        err.starts_with("Error: Invalid parameter \"0\" for -n flag\n"),
        "{err}"
    );
    assert!(err.contains("Usage: dot "), "{err}");
}

#[test]
fn negative_scale_is_rejected_like_upstream() {
    let err = parse_args(&argv(&["-s-3"])).unwrap_err();
    assert!(
        err.starts_with("Invalid parameter \"-3\" for -s flag\n"),
        "{err}"
    );
}

// --------------------------------------- flags recognized but deferred (M0)

#[test]
fn version_flags_are_recognized_not_files() {
    // `run` turns these into the version banner; parse_args only has to accept
    // them and must not file them away as input files (input.c:264-271 treats
    // any `-V…`/`--version` argument this way). Like upstream, the scan stops
    // at the version flag, so arguments after it are never reached.
    for flag in ["-V", "-Vfoo", "--version"] {
        let o = parsed(&["f.gv", flag]);
        assert_eq!(o.files, ["f.gv".to_string()], "{flag}");
        assert!(!parse_args(&argv(&[flag])).is_err(), "{flag}");
    }
    for flag in ["-?", "-?x", "--help"] {
        assert!(parse_args(&argv(&[flag])).is_ok(), "{flag} should parse");
    }
}

#[test]
fn flags_without_options_fields_are_consumed() {
    // `-q`, `-y`, `-x`, `-s`, `-l`, `-P`, `-O`, `-c` and `-L…` exist upstream
    // but have no field in the brief's `Options` yet; they must parse without
    // error and must not leak into the input file list.
    let o = parsed(&[
        "-q", "-y", "-x", "-s", "-l", "libdemo", "-P", "-O", "-c", "-Lm1.5", "f.gv",
    ]);
    assert_eq!(o.files, ["f.gv".to_string()]);
}

#[test]
fn graph_attr_shorthand_applies_to_all_three() {
    // input.c:305-314: `-A` is `global_def` on graph, node and edge.
    let o = parsed(&["-Asize=2"]);
    assert_eq!(o.graph_attrs, [("size".to_string(), "2".to_string())]);
    assert_eq!(o.node_attrs, [("size".to_string(), "2".to_string())]);
    assert_eq!(o.edge_attrs, [("size".to_string(), "2".to_string())]);
}

// --------------------------------------------------------- binary behavior

#[test]
fn version_flag_matches_c() {
    let (_, err, _) = run_dot(&["-V"]);
    assert_eq!(err, "dot - graphviz version 16.1.0\n");
}

#[test]
fn version_flag_exits_zero() {
    let (_, _, code) = run_dot(&["-V"]);
    assert_eq!(code, Some(0));
}

#[test]
fn version_prefix_and_long_forms() {
    for flag in ["-Vfoo", "--version"] {
        let (out, err, code) = run_dot(&[flag]);
        assert_eq!(err, "dot - graphviz version 16.1.0\n", "{flag}");
        assert!(out.is_empty(), "{flag}");
        assert_eq!(code, Some(0), "{flag}");
    }
}

#[test]
fn version_after_dash_dash_is_a_file() {
    let (out, err, code) = run_dot(&["--", "-V"]);
    assert_eq!(err, "");
    assert_eq!(out, "");
    assert_eq!(
        code,
        Some(0),
        "input files are not read until parsing lands"
    );
}

#[test]
fn question_mark_prints_usage_to_stdout_and_exits_zero() {
    // input.c:272-274 → dotneato_usage(argv0, 0): usage goes to stdout and
    // GvExitOnUsage exits 0.
    let exe = env!("CARGO_BIN_EXE_dot");
    let out = Command::new(exe).arg("-?").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected_usage(exe));
    assert!(String::from_utf8_lossy(&out.stderr).is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn long_help_prints_usage_to_stdout() {
    let exe = env!("CARGO_BIN_EXE_dot");
    let out = Command::new(exe).arg("--help").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected_usage(exe));
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn unknown_option_prints_error_and_usage_to_stderr_and_exits_one() {
    let exe = env!("CARGO_BIN_EXE_dot");
    let out = Command::new(exe).arg("-Z").output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The brief gates on the `Usage:` prefix being part of the text.
    assert!(stderr.contains("Usage: "), "stderr was: {stderr:?}");
    assert_eq!(
        stderr,
        format!(
            "Error: dot: option -Z unrecognized\n\n{}",
            expected_usage(exe)
        ),
        "{stderr}"
    );
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn no_input_files_reads_stdin_and_empty_stdin_mirrors_c() {
    // Upstream reads stdin when no input file is named (gvNextInputGraph,
    // input.c:522-527: `input_filenames[0] == NULL` → `fp = stdin`). An empty
    // stream fails the parse at the very first token, reported by the cgraph
    // error path (aagerror, lib/cgraph/scan.l:151) as
    // `Error: <stdin>: syntax error in line 1`; `cmd/dot/dot.c:main` then
    // exits with `gvFreeContext` = `graphviz_errors + agerrors()` = 1.
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: <stdin>: syntax error in line 1\n"
    );
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn nonempty_stdin_is_drained_without_hanging() {
    // Input parsing lands with the cgraph tasks; until then, reading stdin to
    // EOF and exiting 0 quietly is the contract. Revisit this test when the
    // read/layout pipeline is wired into `run`.
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"digraph {}")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
}

#[test]
fn verbose_prints_version_banner_like_upstream() {
    // input.c:239-243 prints the banner once `-v` is seen, during argument
    // initialization. The date is omitted on purpose (deterministic port).
    let (out, err, code) = run_dot(&["-v", "f.gv"]);
    assert_eq!(err, "dot - graphviz version 16.1.0\n");
    assert!(out.is_empty());
    assert_eq!(code, Some(0));
}

#[test]
fn verbose_plus_version_prints_banner_twice_like_upstream() {
    // Upstream prints the banner for `-v` while initializing args
    // (input.c:239) and again for `-V` inside the scan loop (input.c:267).
    let (_, err, code) = run_dot(&["-V", "-v"]);
    assert_eq!(
        err,
        "dot - graphviz version 16.1.0\ndot - graphviz version 16.1.0\n"
    );
    assert_eq!(code, Some(0));
}
