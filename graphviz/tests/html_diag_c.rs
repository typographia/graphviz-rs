//! T8 A9 (DEV-005): the html diagnostic family's stderr bytes, pinned
//! byte-equal against the reference build (the same probes the
//! transcription used).

use std::path::PathBuf;
use std::process::{Command, Stdio};

fn oracle() -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../cross-validate/ref-root/bin/dot");
    if p.is_file() { Some(p) } else { None }
}

fn run(dot: &std::path::Path, src: &str) -> std::process::Output {
    use std::io::Write as _;
    let mut child = Command::new(dot)
        .arg("-Tsvg")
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

/// Each case pins stdout bytes, stderr bytes and the exit code against the
/// reference — the DEV-005 full-equality upgrade over the M0 subset match.
#[test]
fn html_diagnostics_match_the_reference() {
    let Some(dot) = oracle() else {
        panic!("the reference build is required for this pin");
    };
    for src in [
        // A2: the HR/VR grammar positions
        "digraph{a [label=<<TABLE><HR><TR><TD>1</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>1</TD></TR><HR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><VR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</TD><VR></TR></TABLE>>]}",
        // A3: rowless/empty tables
        "digraph{a [label=<<TABLE>x</TABLE>>]}",
        "digraph{a [label=<<TABLE></TABLE>>]}",
        // A1: the fatal arm + the expat catalog
        "digraph{a [label=<<TABLE><TR><TD>1</TD></TR></TABLE></TABLE>>]}",
        "digraph{a->b [label=<<TABLE><HR><TR><TD>1</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><foo>x</foo></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><GARBAGE/>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>&foo;</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>&#0;</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>a & b</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE>x</TABLE>>]}",
        // A5: the doInt family (no trailing newline: the continuation glues)
        "digraph{a [label=<<TABLE CELLBORDER=\"999\" BORDER=\"-1\"><TR><TD>x</TD></TR></TABLE>>]}",
        // A4: the fonttable production (warning-free success)
        "digraph{a [label=<<TABLE><TR><TD><FONT POINT-SIZE=\"24\" COLOR=\"red\"><TABLE><TR><TD>deep</TD></TR></TABLE></FONT></TD></TR></TABLE>>]}",
        // A6: the color-list draw-time check (output still written, exit 1)
        "digraph{a [label=<<TABLE BGCOLOR=\"red;blue\"><TR><TD>x</TD></TR></TABLE>>]}",
        // A7: the once-per-process font metrics notice
        "digraph{a [fontname=\"DefinitelyNotAFont\" label=\"hi\"]}",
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
        assert_eq!(
            ours.stdout,
            theirs.stdout,
            "{src}: stdout"
        );
        assert_eq!(
            String::from_utf8_lossy(&ours.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{src}: stderr"
        );
    }
}
