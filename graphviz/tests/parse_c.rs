//! The lexer/parser end-of-input and identifier-identity pins - a live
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
fn oracle() -> PathBuf {
    under_cross_validate(&["ref-root", "bin", "dot"]).expect(
        "the reference dot is required for the parser pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}
struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
}
fn run(exe: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(exe)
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
        .write_all(src.as_bytes())
        .expect("write source");
    let out = child.wait_with_output().expect("wait dot");
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
    }
}
fn check(src: &str, fmt: &str) {
    let args = ["-T", fmt];
    let theirs = run(&oracle(), &args, src);
    let ours = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
    assert_eq!(
        ours.code,
        theirs.code,
        "exit code for {src:?} -T{fmt}\n  ref stderr: {:?}\n  our stderr: {:?}",
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout),
        "stdout for {src:?} -T{fmt}"
    );
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        String::from_utf8_lossy(&theirs.stderr),
        "stderr for {src:?} -T{fmt}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn unterminated_input_matches_the_reference() {
    let cases = [
        "\"abc\n",
        "// c\n\"abc\n",
        "<b\n",
        "/*x\n",
        "digraph { a; }\n\"tail\n",
        "digraph { a; }\n<b\n",
        "digraph { a; }\n/*x\n",
        "digraph G { \"abc\n",
        "digraph G { a -> \"abc\n",
        "digraph G { a [label=\"abc\n",
        "graph { a -- b; \"x\n",
        "digraph { a[<b\n",
        "digraph G { \"a\nb\n",
    ];
    for src in cases {
        for fmt in ["plain", "canon"] {
            check(src, fmt);
        }
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn quoted_atom_near_text_matches_the_reference() {
    let cases = [
        "\"\"abc\n",
        "\"a\" \"b\"\n",
        "\"a\"x\n",
        "digraph { \"a\" \"b\" }\n",
        "digraph { a [label=\"x\" \"y\"] }\n",
        "digraph { a; }\n\"a\" \"b\"\n",
        "<b>x</b>\n",
    ];
    for src in cases {
        check(src, "plain");
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn badly_delimited_number_warning_precedes_the_error() {
    for src in ["1.2.3\n", "digraph{a[label=1.2.3]}\n", "digraph{1.2.3}\n"] {
        check(src, "plain");
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_brace_stops_the_scan() {
    for src in [
        "digraph { a; }\n1.2.3\n",
        "digraph { a; }\ndigraph { b; }\n",
        "digraph { a; } digraph { b; }\n",
        "digraph { a; }\n\"tail\n\"more\n",
    ] {
        check(src, "plain");
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_identifiers_are_distinct_and_print_bracketed() {
    let cases = [
        "digraph { \"b\"; <b> }\n",
        "digraph { <b>; \"b\" }\n",
        "digraph { <a> -> <b> }\n",
        "graph { <x> -- <y> }\n",
        "digraph { <b> [label=\"q\"] }\n",
        "digraph { subgraph <s> { a } }\n",
        "digraph { <b> -> <b> }\n",
        "digraph { <b>; b; <b> }\n",
    ];
    for src in cases {
        for fmt in ["canon", "dot", "gv", "svg"] {
            check(src, fmt);
        }
    }
}
