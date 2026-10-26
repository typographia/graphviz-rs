//! The lexer/parser end-of-input and identifier-identity pins - a live
//! byte-compare against the reference build at test time (the ta_fix_c
//! convention: no committed goldens, panic when the oracle is absent).
//!
//! Three behaviours are pinned here, all of them parser-visible and none of
//! them reachable through a well-formed graph:
//!
//! * **End of input inside a string or comment.**  flex ends the scan (token
//!   0) instead of raising a scanner error; C's parser then either accepts the
//!   EOF (a graph already closed, or nothing started yet - exit 0, no output)
//!   or rejects it, and only the rejection makes `aagerror` print the
//!   start-condition note (`scanning a quoted string (missing endquote? ...)`
//!   plus `String starting:"...`, scan.l:164-176).
//! * **`near ...` is the LAST flex pattern, not the whole token.**  A quoted
//!   atom's closing quote (and an HTML string's closing angle) is its own
//!   rule, so `""abc` reports `near '"'`.
//! * **HTML-spelled identifiers are their own objects.**  C's string table
//!   keys on (text, is_html) (`refstr_eq`, refstr.c:43-50), so `"b"` and
//!   `<b>` are two nodes, and the writers print the HTML one as `<b>`
//!   (`agstrcanon`, write.c:209-213).
//!
//! `-Tplain` is deliberately absent from the identifier cases: the reference
//! prints a freed buffer where `\N` substitutes an HTML-spelled name
//! (measured - the same run gives different bytes each time), which is the
//! DEV-004 nondeterministic-reference class.  Every other surface is stable.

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

/// The reference dot binary.  Panics when absent (RULEBOOK section 7.6).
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

/// Compares stdout + stderr + exit code for one source on one format.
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
        // nothing has started: the EOF ends an empty graph, exit 0, no bytes
        "\"abc\n",
        "// c\n\"abc\n",
        "<b\n",
        "/*x\n",
        // a complete graph, then the trailing string: the first graph still
        // renders and the channel ends at the EOF
        "digraph { a; }\n\"tail\n",
        "digraph { a; }\n<b\n",
        "digraph { a; }\n/*x\n",
        // inside a body: the parser rejects the EOF and aagerror adds the note
        "digraph G { \"abc\n",
        "digraph G { a -> \"abc\n",
        "digraph G { a [label=\"abc\n",
        "graph { a -- b; \"x\n",
        "digraph { a[<b\n",
        // a string closed on a later line reports that line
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
        // yytext is the closing quote, not the whole token
        "\"\"abc\n",
        "\"a\" \"b\"\n",
        "\"a\"x\n",
        "digraph { \"a\" \"b\" }\n",
        "digraph { a [label=\"x\" \"y\"] }\n",
        "digraph { a; }\n\"a\" \"b\"\n",
        // an HTML string ends on its own closing-angle rule (no graph, so
        // no HTML-spelled node exists to hit the reference's freed-buffer
        // -Tplain label)
        "<b>x</b>\n",
    ];
    for src in cases {
        check(src, "plain");
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn badly_delimited_number_warning_precedes_the_error() {
    // chkNum warns while the token is scanned, so the warning prints even
    // when the parser rejects that very token.
    for src in ["1.2.3\n", "digraph{a[label=1.2.3]}\n", "digraph{1.2.3}\n"] {
        check(src, "plain");
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_brace_stops_the_scan() {
    // endgraph's aglexeof stops the scanner at the root brace, so the text
    // after it belongs to the NEXT agconcat call (its diagnostics restart at
    // line 1) and never raises warnings inside this graph's parse.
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
        // two nodes, not one: the id table keys on (text, is_html)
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
