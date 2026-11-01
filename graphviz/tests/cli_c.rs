//! The -c config path (args.c:100-102 -> input.c:246-250).
//!
//! C's config pre-pass sets gvc->common.config for every "-c..." argument,
//! wherever it sits; dotneato_args_initialize then runs
//!
//!     gvconfig(gvc, true);
//!     graphviz_exit(0);
//!
//! before its flag loop, i.e. before -T/-K/-V/-? are examined and before any
//! input is opened.  The pinned build is static (DEMAND_LOADING=0), so
//! gvconfig writes nothing: the only bytes a -c run can produce are the
//! 46-byte -v banner, printed just above the check (input.c:239-243).
//!
//! The consequence the pins below lock down: -c suppresses everything else on
//! the command line, including flags that would otherwise be errors.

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

fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write");
    child.wait_with_output().expect("wait")
}

fn run_dot(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

fn run_ref(dot: &Path, args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(dot), args, stdin)
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn config_flag_matches_the_reference() {
    let Some(dot) = oracle() else { return };

    // A readable input proves the run stops before gvNextInputGraph: the same
    // file renders 28 kB of svg without -c.
    let dir = std::env::temp_dir().join(format!("gv-rs-cli-c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("t.gv");
    std::fs::write(&input, "digraph{a->b}\n").unwrap();
    let input = input.to_str().unwrap().to_string();

    let cases: &[&[&str]] = &[
        &["-c"],
        &["-c", "-v"],
        &["-c", "-Tbogus"],
        &["-c", "-V"],
        &["-c", "-Z"],
        &["-c", "-Kbogus"],
        &["-c", "-?"],
        &["-c", "-P"],
        &["-c", "-Tsvg", &input],
        &["-c", "-Tcanon", &input],
        &["-Z", "-c"],
        &["-Tbogus", "-c"],
        &["-cfoo"],
        &["-c", "missing.gv"],
        &["-v", "-c"],
    ];

    for args in cases {
        let ours = run_dot(args, b"");
        let theirs = run_ref(&dot, args, b"");
        assert_eq!(ours.status.code(), theirs.status.code(), "{args:?} rc");
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{args:?} stdout"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{args:?} stderr"
        );
    }

    // The rendered-bytes control: without -c the input is read and drawn.
    let plain = run_ref(&dot, &["-Tsvg", &input], b"");
    assert!(!plain.stdout.is_empty(), "control: -Tsvg renders the input");

    let _ = std::fs::remove_dir_all(&dir);
}
