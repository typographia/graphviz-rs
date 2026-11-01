//! Tests for `dot` argument parsing: `graphviz::cli::parse_args` plus the
//! observable behavior of the `dot` binary. Flag semantics mirror upstream
//! `$GV_C/lib/common/input.c` (`dotneato_args_initialize`, `getFlagOpt`) and
//! `$GV_C/lib/common/args.c` (`gvParseArgs`); the usage text is pinned
//! byte-exactly against `dotneato_usage`.

use std::io::Write;
use std::process::{Command, Stdio};

use graphviz::cli::{FdpParams, Options, parse_args};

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
    // `Stdio::null()` for stdin: runs that reach the not-yet-implemented input
    // path must not hang on the runner's stdin, and null is exactly the empty
    // stream the oracle sees from `dot < /dev/null`.
    run_dot_with_stdin(args, Stdio::null())
}

fn run_dot_with_stdin(args: &[&str], stdin: Stdio) -> (String, String, Option<i32>) {
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
        .stdin(stdin)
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
fn graph_attr_without_value_records_true() {
    // `global_def` (input.c:180) defaults the right-hand side to `"true"`,
    // which the reference binary prints for `-Gdpi` (`graph [dpi=true]`).
    assert_eq!(
        parsed(&["-Gdpi"]).graph_attrs,
        [("dpi".to_string(), "true".to_string())]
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
    assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n");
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
        assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n", "{flag}");
        assert!(out.is_empty(), "{flag}");
        assert_eq!(code, Some(0), "{flag}");
    }
}

#[test]
fn version_after_dash_dash_is_a_file() {
    // Brief extension: `--` terminates option parsing (upstream has no `--`
    // and reports `option -- unrecognized`). Everything after it is an input
    // file, so `-V` is now opened as one — C's open-failure path
    // (input.c:529, probed on the oracle): `Error: dot: can't open -V: No
    // such file or directory`, `graphviz_errors++` per unopenable file,
    // `gvFreeContext` returns that count, `main` exits `MAX(rc, …)` = 2.
    let (out, err, code) = run_dot(&["--", "-V"]);
    assert_eq!(
        err,
        "Error: dot: can't open -V: No such file or directory\n"
    );
    assert_eq!(out, "");
    assert_eq!(code, Some(2));
}

/// `-c` is not a flag-loop side effect: `dotneato_args_initialize` runs
/// `gvconfig(gvc, true); graphviz_exit(0);` (input.c:246-250) before the loop,
/// so nothing else on the command line is examined.  This static build's
/// `gvconfig` writes no configuration, so every spelling is silent with rc 0
/// (probed on the oracle: 0 bytes on both streams).
#[test]
fn config_flag_exits_before_the_flag_loop() {
    for args in [
        &["-c"][..],
        &["-c", "-Tbogus"][..],
        &["-c", "-V"][..],
        &["-c", "-Z"][..],
        &["-c", "-Kbogus"][..],
        &["-c", "-?"][..],
        &["-c", "-P"][..],
        &["-c", "missing.gv"][..],
        &["-Z", "-c"][..],
        &["-Tbogus", "-c"][..],
        &["-cfoo"][..],
    ] {
        let (out, err, code) = run_dot(args);
        assert_eq!(code, Some(0), "{args:?}");
        assert!(out.is_empty(), "{args:?}: {out}");
        assert!(err.is_empty(), "{args:?}: {err}");
    }
}

/// The `-v` banner is printed before the config check (input.c:239-243), so
/// `-c -v` is the one `-c` spelling that emits anything: those 46 bytes.
#[test]
fn config_flag_keeps_the_verbose_banner() {
    let (out, err, code) = run_dot(&["-c", "-v"]);
    assert!(out.is_empty());
    assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n");
    assert_eq!(code, Some(0));
}

/// `-c` stops before `gvNextInputGraph`, so a readable input is never opened
/// and never rendered — the file exists, yet stdout stays empty.
#[test]
fn config_flag_does_not_read_its_input() {
    let dir = std::env::temp_dir().join(format!("gv-rs-c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("t.gv");
    std::fs::write(&input, "digraph{a->b}\n").unwrap();

    let (out, err, code) = run_dot(&["-c", "-Tsvg", input.to_str().unwrap()]);
    assert!(out.is_empty(), "-c renders nothing");
    assert!(err.is_empty(), "-c reports nothing");
    assert_eq!(code, Some(0));
    assert!(!dir.join("t.gv.svg").exists(), "-c writes no file");

    let _ = std::fs::remove_dir_all(&dir);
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
fn empty_stdin_is_drained_silently_like_c() {
    // Upstream reads stdin when no input file is named (gvNextInputGraph,
    // input.c:522-527: `input_filenames[0] == NULL` → `fp = stdin`). An empty
    // stream is *not* an error there: the oracle prints nothing and exits 0
    // for `dot < /dev/null` (also with -Tcanon/-Tsvg, and for a lone `\n`,
    // spaces-only, or comment-only input). `Error: <stdin>: syntax error in
    // line 1` + exit 1 needs a real parse error, i.e. the parser tasks; until
    // they land this placeholder only has to drain stdin and stay quiet.
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
}

#[test]
fn nonempty_stdin_is_read_without_hanging() {
    // The input pipeline is wired (Task 11): stdin is read to EOF and the
    // graph is rendered — canon bytes here, since `-Tcanon` is exact.
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon"])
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
    assert_eq!(out.stdout, b"digraph {\n\tnode [label=\"\\N\"];\n}\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn verbose_prints_version_banner_like_upstream() {
    // input.c:239-243 prints the banner once `-v` is seen, during argument
    // initialization. The date is omitted on purpose (deterministic port);
    // upstream's plugin dump (`Using layout: …` and the lists that follow)
    // lands with the plugin/config task.
    let (out, err, code) = run_dot(&["-v", "-Tcanon"]);
    assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n");
    assert!(out.is_empty());
    assert_eq!(code, Some(0));
}

#[test]
fn verbose_level_zero_prints_no_banner() {
    // args.c:92-95: an attached digit replaces the level with `atoi`, so
    // `-v0` (and `-v0x`, `dot -v0` probed) is level 0 — parsed as verbose=0,
    // no banner.
    assert!(!parsed(&["-v0"]).verbose);
    assert!(!parsed(&["-v0x"]).verbose);
    assert!(parsed(&["-vZ"]).verbose, "a non-digit keeps level 1");
    let (out, err, code) = run_dot(&["-v0", "-Tcanon"]);
    assert_eq!(err, "", "-v0 prints no banner");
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
        "dot - graphviz version 16.1.0 (20260904.0139)\ndot - graphviz version 16.1.0 (20260904.0139)\n"
    );
    assert_eq!(code, Some(0));
}

// ------------------------------------ review round: oracle-verified deltas

#[test]
fn verbose_swallows_the_rest_of_its_argument_like_c() {
    // `config_extra_args` (lib/common/args.c:92-95) consumes every argument
    // whose second character is `v`, digits or not, so nothing bundled after
    // the `v` ever reaches the flag loop: `dot -verbose`, `dot -vfoo` and even
    // `dot -vZ` are all verbose with rc 0 (probed), not
    // `option -Z unrecognized`.
    for arg in ["-verbose", "-vfoo", "-vZ", "-v2x"] {
        let (out, err, code) = run_dot(&[arg]);
        assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n", "{arg}");
        assert!(out.is_empty(), "{arg}");
        assert_eq!(code, Some(0), "{arg}");
    }
    let o = parsed(&["-vZ"]);
    assert!(o.verbose, "-vZ sets verbose");
    assert!(o.files.is_empty(), "-vZ is not an input file");
}

#[test]
fn quiet_flag_warns_on_nonpositive_level_like_c() {
    // input.c:384-397: an attached level is read with atoi; <= 0 draws a
    // plain `fprintf` warning — no `Error: ` prefix, no usage, no exit — and
    // parsing continues (all probed: rc 0, empty stdout).
    for (arg, level) in [("-q0", "0"), ("-qfoo", "foo"), ("-q-3", "-3")] {
        let (out, err, code) = run_dot(&[arg]);
        assert_eq!(
            err,
            format!("Invalid parameter \"{level}\" for -q flag - ignored\n"),
            "{arg}"
        );
        assert!(out.is_empty(), "{arg}");
        assert_eq!(code, Some(0), "{arg}");
    }
    for arg in ["-q", "-q1", "-q2x"] {
        let (_, err, code) = run_dot(&[arg]);
        assert!(err.is_empty(), "{arg}: {err}");
        assert_eq!(code, Some(0), "{arg}");
    }
}

#[test]
fn quiet_warning_ordering_matches_c() {
    // The banner comes from argument initialization (input.c:239-243) and the
    // warning from the ordered flag loop, so `-v -q0` is banner first;
    // `-q0 -V` warns before the `-V` banner, while `-V -q0` exits at `-V` and
    // never warns (all three probed).
    let (_, err, code) = run_dot(&["-v", "-q0"]);
    assert_eq!(
        err,
        "dot - graphviz version 16.1.0 (20260904.0139)\nInvalid parameter \"0\" for -q flag - ignored\n"
    );
    assert_eq!(code, Some(0));

    let (_, err, code) = run_dot(&["-q0", "-V"]);
    assert_eq!(
        err,
        "Invalid parameter \"0\" for -q flag - ignored\ndot - graphviz version 16.1.0 (20260904.0139)\n"
    );
    assert_eq!(code, Some(0));

    let (_, err, code) = run_dot(&["-V", "-q0"]);
    assert_eq!(err, "dot - graphviz version 16.1.0 (20260904.0139)\n");
    assert_eq!(code, Some(0));
}

#[test]
fn quiet_warning_precedes_a_later_error_like_c() {
    // Probed: `dot -q0 -Z` warns, then reports `-Z` with usage, rc 1.
    let exe = env!("CARGO_BIN_EXE_dot");
    let out = Command::new(exe)
        .args(["-q0", "-Z"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        stderr,
        format!(
            "Invalid parameter \"0\" for -q flag - ignored\n\
             Error: dot: option -Z unrecognized\n\n{}",
            expected_usage(exe)
        ),
        "{stderr}"
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}

#[test]
fn no_layout_follows_c_atoi_on_overflow() {
    // `Nop = atoi(arg + 2)` (lib/common/args.c:51) is glibc's
    // `(int)strtol`: saturation at LONG_MAX/LONG_MIN, then truncation to the
    // low 32 bits. Probed: `-n2147483647` is accepted, `-n2147483648`
    // (`(int)…` = INT_MIN) and `-n4294967296` (`(int)…` = 0) are rejected.
    let err = parse_args(&argv(&["-n4294967296"])).unwrap_err();
    assert!(
        err.starts_with("Error: Invalid parameter \"4294967296\" for -n flag\n"),
        "{err}"
    );
    assert!(err.contains("Usage: dot "), "{err}");

    assert_eq!(
        parsed(&["-n2147483647"]).no_layout,
        u8::MAX,
        "accepted; the brief fixes `no_layout: u8`, so the level saturates"
    );
    assert_eq!(
        parsed(&["-n2x"]).no_layout,
        2,
        "atoi stops at the first non-digit"
    );
    assert_eq!(
        parsed(&["-n 2"]).no_layout,
        2,
        "atoi skips leading whitespace (probed: `dot -n\\ 2` rc 0)"
    );
}

#[test]
fn no_layout_overflow_matches_c_end_to_end() {
    let (out, err, code) = run_dot(&["-n4294967296"]);
    assert!(
        err.starts_with("Error: Invalid parameter \"4294967296\" for -n flag\n"),
        "{err}"
    );
    assert!(err.contains("Usage: "), "{err}");
    assert_eq!(code, Some(1));
    assert!(out.is_empty());

    let (_, err, code) = run_dot(&["-n2147483647"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.is_empty(), "{err}");
}

// ----------------------------------------------------------------- W1: -x/-L

#[test]
fn x_flag_sets_reduce() {
    // args.c:46-48 (neato pre-pass) and input.c:412-414 (main loop) both just
    // set `Reduce = true`; the whole argument is consumed either way.
    assert!(!parsed(&[]).reduce);
    assert!(parsed(&["-x"]).reduce);
    // neither C site reads past the flag character, so the whole argument is
    // consumed (`-xwhatever` sets Reduce and drops the tail, like `-v`)
    let o = parsed(&["-xwhatever", "f.gv"]);
    assert!(o.reduce);
    assert_eq!(o.files, ["f.gv".to_string()]);
    let o = parsed(&["-x", "f.gv"]);
    assert!(o.reduce);
    assert_eq!(o.files, ["f.gv".to_string()]);
}

#[test]
fn fdp_l_flags_parse_per_setfdpattr() {
    // args.c:150-185 field for field; the static defaults are
    // globals.c:22-35.
    let d = FdpParams::default();
    assert!(d.use_grid && d.use_new);
    assert_eq!(d.num_iters, -1);
    assert_eq!(d.unscaled, 50);
    assert_eq!(d.c, 0.0);
    assert_eq!(d.tfact, 1.0);
    assert_eq!(d.t0, -1.0);
    assert_eq!(d.mlimit, f64::INFINITY);

    let o = parsed(&["-Lg", "-LO"]);
    assert!(!o.fdp.use_grid);
    assert!(!o.fdp.use_new);

    let o = parsed(&["-Ln20", "-LU30", "-LC2.5", "-LT0.9", "-LT*3", "-Lm10"]);
    assert_eq!(o.fdp.num_iters, 20);
    assert_eq!(o.fdp.unscaled, 30);
    assert_eq!(o.fdp.c, 2.5);
    assert_eq!(o.fdp.t0, 0.9);
    assert_eq!(o.fdp.tfact, 3.0);
    assert_eq!(o.fdp.mlimit, 10.0);

    // strtod/strtol prefix semantics: trailing garbage ignored
    let o = parsed(&["-Ln20x", "-Lm2.5junk"]);
    assert_eq!(o.fdp.num_iters, 20);
    assert_eq!(o.fdp.mlimit, 2.5);
}

#[test]
fn fdp_l_unknown_letter_warns_and_continues() {
    // args.c:183-184, probed: `dot -Lzz=1 -Tcanon` prints the warning with
    // the whole flag body and proceeds (rc 0)
    let (out, err, code) = run_dot(&["-Lzz=1", "-Tcanon", "/dev/null"]);
    assert_eq!(err, "Warning: unknown flag -Lzz=1 - ignored\n");
    assert_eq!(code, Some(0));
    assert!(out.is_empty(), "/dev/null is an empty input: no pages");

    // stdin-fed: the warning precedes the rendered page
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-L", "-Tcanon"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"digraph{a->b}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Warning: unknown flag -L - ignored\n"
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(!out.stdout.is_empty());
}

#[test]
fn fdp_l_bad_value_errors_with_usage() {
    // setDouble/setInt's `agerrorf` + `dotneato_usage(argv0, 1)`; probed
    // shapes — the `%s` starts one char before the value (the letter; the
    // `*` for -LT*abc, whose `T` never appears)
    let (out, err, code) = run_dot(&["-Lmfoo", "-Tcanon", "/dev/null"]);
    assert!(out.is_empty());
    // the Usage line interpolates argv[0] verbatim, so only the head is
    // pinned here
    assert!(
        err.starts_with("Error: bad value in flag -Lmfoo - ignored\nUsage: "),
        "{err}"
    );
    assert_eq!(code, Some(1));

    let (out, err, code) = run_dot(&["-LT*abc", "-Tcanon", "/dev/null"]);
    assert!(out.is_empty());
    assert!(
        err.starts_with("Error: bad value in flag -L*abc - ignored\nUsage: "),
        "{err}"
    );
    assert_eq!(code, Some(1));

    // parse-level twin of the first shape
    let err = parse_args(&argv(&["-Lmfoo"])).unwrap_err();
    assert!(err.starts_with("Error: bad value in flag -Lmfoo - ignored\n"));
}

/// The `-Glayout=` NO_SUPPORT path (gvlayout.c:66-74): the injected graph
/// attribute names an unknown engine, so `gvLayoutJobs` reports the layout
/// type plus the plugin list, then the "not done" line, writes nothing,
/// and exits 1. This is a *different* message site from `-K` (input.c:343-
/// 361), so the `-Kbogus` tests cannot see a drift here.
#[test]
fn glayout_unknown_engine_reports_the_layout_type_and_writes_nothing() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Glayout=bogus", "-Tcanon"])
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
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        concat!(
            "Error: Layout type: \"bogus\" not recognized. Use one of: ",
            "circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi\n",
            "Error: Layout was not done.  Missing layout plugins? \n"
        )
    );
    assert_eq!(out.status.code(), Some(1));
}

// ------------------------------------------------------------------- -O

/// `-O` (args.c:97-99, gvdevice.c:85-113): one file per rendered graph, named
/// `<input>.<format>` (plus `.<n>` for the n-th graph of the same input), the
/// `-o` name ignored, and `noname.gv` for stdin.
#[test]
fn auto_output_filename_matches_upstream() {
    let dir = std::env::temp_dir().join(format!("gv-rs-o-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("t.gv");
    std::fs::write(&input, "digraph{a->b}\n").unwrap();
    let multi = dir.join("m.gv");
    std::fs::write(&multi, "digraph{a->b}\ndigraph{c->d}\n").unwrap();

    // the oracle for the bytes: the same run without -O
    let (want_svg, _, _) = run_dot(&["-Tsvg", input.to_str().unwrap()]);

    let st = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tsvg", "-O", input.to_str().unwrap()])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(0));
    let got = std::fs::read_to_string(dir.join("t.gv.svg")).expect("t.gv.svg written");
    assert_eq!(got, want_svg, "-O bytes must equal the stdout bytes");

    // every graph of one input gets its own file; -o is ignored
    let st = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon", "-O", "-o", "ignored.canon", multi.to_str().unwrap()])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(0));
    assert!(dir.join("m.gv.canon").is_file(), "first graph -> m.gv.canon");
    assert!(dir.join("m.gv.2.canon").is_file(), "second graph -> m.gv.2.canon");
    assert!(
        !dir.join("ignored.canon").exists(),
        "-O causes the -o name to be ignored"
    );

    // stdin has no filename: C falls back to noname.gv
    let st = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tcanon", "-O"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin.take().unwrap().write_all(b"digraph{a->b}\n")?;
            c.wait()
        })
        .unwrap();
    assert_eq!(st.code(), Some(0));
    assert!(dir.join("noname.gv.canon").is_file(), "stdin -> noname.gv.canon");

    let _ = std::fs::remove_dir_all(&dir);
}


/// `user_spline`'s fallback (neatoinit.c:263-347): a `pos` that does not
/// parse (here: a point count that is not 3n+1) makes C warn and route the
/// edge normally.  The port routes too — the refusal is reserved for a spline
/// that actually parsed.
#[test]
fn nop2_malformed_edge_pos_falls_back_to_routing() {
    let dir = std::env::temp_dir().join(format!("gv-rs-nop2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let with = dir.join("bad.gv");
    std::fs::write(
        &with,
        "digraph{a[pos=\"0,0!\"];b[pos=\"72,0!\"];a->b[pos=\"e,10,0 0,0 5,0 10,0\"]}\n",
    )
    .unwrap();
    let without = dir.join("plain.gv");
    std::fs::write(
        &without,
        "digraph{a[pos=\"0,0!\"];b[pos=\"72,0!\"];a->b}\n",
    )
    .unwrap();

    let (bad, bad_err, code) = run_dot(&["-Knop2", "-Tplain", with.to_str().unwrap()]);
    assert_eq!(code, Some(0), "C warns and renders, rc 0; stderr={bad_err}");
    let (plain, _, _) = run_dot(&["-Knop2", "-Tplain", without.to_str().unwrap()]);
    assert_eq!(bad, plain, "a rejected pos routes exactly like no pos at all");

    let _ = std::fs::remove_dir_all(&dir);
}


/// `-P` (gvplugin.c:487-801): the plugin graph, byte-for-byte against the
/// pinned build's canon output (stored as a golden — the registry is fixed for
/// a build, so this pins the construction order, the alias hacks and the
/// invisible scaffolding at once).
#[test]
fn plugin_graph_matches_the_reference_canon() {
    let (out, err, code) = run_dot(&["-P", "-Tcanon"]);
    assert_eq!(code, Some(0), "stderr={err}");
    assert_eq!(err, "");
    let want = include_str!("data/plugins.canon");
    assert_eq!(out, want, "-P -Tcanon must equal the pinned reference");

    // -P ignores its inputs, including ones that do not exist
    let (out2, _, code2) = run_dot(&["-P", "-Tcanon", "/nonexistent/nope.gv"]);
    assert_eq!(code2, Some(0));
    assert_eq!(out2, want);
}


/// Graph layers are an emit-side filter, so the same graph renders three
/// ways: one layer is indistinguishable from no attribute, several get one
/// `<g class="layer">` page each, and zero tokenises to no page at all.
#[test]
fn graph_layers_wrap_one_page_each() {
    let dir = std::env::temp_dir().join("gvrs_layers");
    std::fs::create_dir_all(&dir).unwrap();
    let body = "digraph G { layers=\"%s\"; a [layer=a]; b [layer=b]; a -> b }\n";
    for (layers, wrappers) in [("a", 0), ("a,b", 0), ("a:b", 2), ("a:b:c", 3)] {
        let path = dir.join(format!("l{}.gv", layers.len()));
        std::fs::write(&path, body.replace("%s", layers)).unwrap();
        let (out, err, code) = run_dot(&["-Tsvg", path.to_str().unwrap()]);
        assert_eq!(code, Some(0), "layers={layers:?} err={err}");
        assert_eq!(
            out.matches("class=\"layer\"").count(),
            wrappers,
            "layers={layers:?}"
        );
    }
    // `layers=""` tokenises to nothing and C emits no page
    let path = dir.join("empty.gv");
    std::fs::write(&path, body.replace("%s", "")).unwrap();
    let (out, _, code) = run_dot(&["-Tsvg", path.to_str().unwrap()]);
    assert_eq!(code, Some(0));
    assert!(!out.contains("class=\"graph\""), "no page expected");
    let _ = std::fs::remove_dir_all(&dir);
}
