//! T8 A9 (DEV-005): the html diagnostic family's stderr bytes, pinned
use std::path::PathBuf;
use std::process::{Command, Stdio};
fn oracle() -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [manifest.join(".."), manifest.join("../../../..")] {
        let p = root.join("cross-validate/ref-root/bin/dot");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}
fn run(dot: &std::path::Path, src: &str) -> std::process::Output {
    run_args(dot, &["-Tsvg"], src)
}
fn run_args(dot: &std::path::Path, args: &[&str], src: &str) -> std::process::Output {
    use std::io::Write as _;
    let mut child = Command::new(dot)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(src.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
#[test]
fn html_diagnostics_match_the_reference() {
    let Some(dot) = oracle() else {
        eprintln!(
            "SKIP html diag oracle check: cross-validate/ref-root/bin/dot missing \
             (build the C reference with cross-validate/build-ref.sh)"
        );
        return;
    };
    for src in [
        "digraph{a [label=<<TABLE><HR><TR><TD>1</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>1</TD></TR><HR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><VR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</TD><VR></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE>x</TABLE>>]}",
        "digraph{a [label=<<TABLE></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>1</TD></TR></TABLE></TABLE>>]}",
        "digraph{a->b [label=<<TABLE><HR><TR><TD>1</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><foo>x</foo></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><GARBAGE/>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>&foo;</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>&#0;</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>a & b</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE>x</TABLE>>]}",
        "digraph{a [label=<<TABLE CELLBORDER=\"999\" BORDER=\"-1\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><FONT POINT-SIZE=\"24\" COLOR=\"red\"><TABLE><TR><TD>deep</TD></TR></TABLE></FONT></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE BGCOLOR=\"red;blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [fontname=\"DefinitelyNotAFont\" label=\"hi\"]}",
        "digraph { a [label=<<TABLE><TR><TD SIDES=\"lx\" BORDER=\"2\">x</TD></TR></TABLE>>]; }",
        "digraph{a [label=<<TABLE><TR><TD><FONT FOO=\"1\">x</FONT></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><BR FOO=\"1\"/>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE FOO=\"1\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD FOO=\"1\" BaR=\"2\">x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<table><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</table>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</TD></TR></TABLE></HTML>>]}",
        "digraph{a [label=<<GARBAGE\n/>x>]}",
        "digraph{a [label=<<GARBAGE\n\n>x>]}",
        "digraph{a [label=<<GARBAGE/>yy zz>]}",
        "digraph{a [label=<<TABLE><TR><TD><B><GARBAGE/>x</B></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</TD></TR></TABLE>>]; charset=koi8}",
        "digraph{a [label=\"plain\"]; charset=koi8}",
        "digraph{a [label=\"plain\"]; charset=\"\"}",
        "digraph{a [label=<<TABLE FIXEDSIZE=\"TRUE\" WIDTH=\"10\" HEIGHT=\"10\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE FIXEDSIZE=\"TRUE\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD FIXEDSIZE=\"TRUE\" WIDTH=\"5\" HEIGHT=\"5\">xxxx</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD FIXEDSIZE=\"TRUE\" WIDTH=\"20\" HEIGHT=\"20\"><TABLE><TR><TD>xx</TD></TR></TABLE></TD></TR></TABLE>>]}",
    ] {
        let ours = run(std::path::Path::new(env!("CARGO_BIN_EXE_dot")), src);
        let theirs = run(&dot, src);
        assert_eq!(
            ours.status.code(),
            theirs.status.code(),
            "{src}: exit code (ours {:?} vs theirs {:?})",
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
        );
        assert_eq!(ours.stdout, theirs.stdout, "{src}: stdout");
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{src}: stderr"
        );
    }
}
#[test]
fn html_diagnostics_are_raised_at_init() {
    let Some(dot) = oracle() else {
        eprintln!(
            "SKIP html diag oracle check: cross-validate/ref-root/bin/dot missing \
             (build the C reference with cross-validate/build-ref.sh)"
        );
        return;
    };
    let cases: [&str; 14] = [
        "digraph{a[label=<<B>x</I>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&bogus;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a->b[label=<<B>x</I>>]}",
        "digraph{a->b[xlabel=<<B>x</I>>]}",
        "digraph{a->b[headlabel=<<B>x</I>>]}",
        "digraph{a->b[taillabel=<<B>x</I>>]}",
        "digraph{node[pos=\"0,0!\"]; a->b[label=<<B>x</I>>]}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a->b[label=<<B>x</I>>]}",
        "digraph{a[xlabel=<<TABLE><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a[xlabel=<<B>x</I>>]}",
        "digraph{a[xlabel=<<B>x</I>>]; b}",
        "digraph{a[pos=\"0,0!\"]; a[xlabel=<<B>x</I>>]}",
        "digraph{a[pos=\"0,0!\"]; a[xlabel=<<B>x</B>>]}",
        "digraph{a[pos=\"0,0!\"]; a[xlabel=<<B>x</I>>]; b[pos=\"1,0!\"]; a->b}",
    ];
    for src in cases {
        for args in [&["-Tsvg"][..], &["-Knop1", "-Tsvg"], &["-Knop2", "-Tsvg"]] {
            let ours = run_args(std::path::Path::new(env!("CARGO_BIN_EXE_dot")), args, src);
            let theirs = run_args(&dot, args, src);
            let label = format!("{args:?} {src:?}");
            assert_eq!(
                ours.status.code(),
                theirs.status.code(),
                "{label}: exit code (ours {:?} vs theirs {:?})",
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
            );
            assert_eq!(ours.stdout, theirs.stdout, "{label}: stdout");
            assert_eq!(
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
                "{label}: stderr"
            );
        }
    }
}
#[test]
fn expat_rejects_invalid_utf8_and_unknown_encodings() {
    use std::io::Write as _;
    fn run_bytes(dot: &std::path::Path, args: &[&str], src: &[u8]) -> std::process::Output {
        let mut child = Command::new(dot)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn dot");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(src)
            .expect("write stdin");
        child.wait_with_output().expect("wait")
    }
    let Some(dot) = oracle() else {
        eprintln!(
            "SKIP html diag oracle check: cross-validate/ref-root/bin/dot missing \
             (build the C reference with cross-validate/build-ref.sh)"
        );
        return;
    };
    let cases: &[(&str, &[u8])] = &[
        ("text", b"digraph{a [label=<\xff>]}\n"),
        (
            "attr",
            b"digraph{a [label=<<TABLE HREF=\"\xff\"><TR><TD>x</TD></TR></TABLE>>]}\n",
        ),
        ("truncated", b"digraph{a [label=<\xc3>]}\n"),
        ("overlong", b"digraph{a [label=<\xc0\x80>]}\n"),
        ("lone-continuation", b"digraph{a [label=<\x80>]}\n"),
        ("surrogate", b"digraph{a [label=<\xed\xa0\x80>]}\n"),
        ("edge-label", b"digraph{a -> b [label=<\xff>]}\n"),
        ("graph-label", b"digraph{label=<\xff>; a}\n"),
        (
            "cluster-label",
            b"digraph{subgraph cluster_x {label=<\xff>; a}}\n",
        ),
        ("big5", b"digraph{charset=big5; a [label=<x>]}\n"),
        ("big5-dash", b"digraph{charset=big-5; a [label=<x>]}\n"),
        ("latin1-ok", b"digraph{charset=latin1; a [label=<\xff>]}\n"),
        ("utf8-ok", b"digraph{a [label=<\xc3\xa9>]}\n"),
        ("big5-no-html", b"digraph{charset=big5; a -> b}\n"),
    ];
    for (name, src) in cases {
        for args in [&["-Tcanon"][..], &["-Tsvg"]] {
            let ours = run_bytes(std::path::Path::new(env!("CARGO_BIN_EXE_dot")), args, src);
            let theirs = run_bytes(&dot, args, src);
            let label = format!("{name} {args:?}");
            assert_eq!(
                ours.status.code(),
                theirs.status.code(),
                "{label}: exit code (ours {:?} vs theirs {:?})",
                String::from_utf8_lossy(&ours.stderr),
                String::from_utf8_lossy(&theirs.stderr),
            );
            assert_eq!(ours.stdout, theirs.stdout, "{label}: stdout");
            assert_eq!(ours.stderr, theirs.stderr, "{label}: stderr");
        }
    }
}
