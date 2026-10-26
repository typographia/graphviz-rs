//! T8 A9 (DEV-005): the html diagnostic family's stderr bytes, pinned
//! byte-equal against the reference build (the same probes the
//! transcription used).

use std::path::PathBuf;
use std::process::{Command, Stdio};

fn oracle() -> Option<PathBuf> {
    // Two candidate roots, mirroring svg_c's under_cross_validate: the main
    // checkout is one level up from the crate, the worktree four levels up,
    // and the worktree's own cross-validate may not carry the generated
    // reference assets — the main checkout's do.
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
        // T8 weed F3: SIDES with an unknown character — the warning does not
        // raise the warn flag (no `in label of` continuation) and the parsed
        // sides still land (the left-only border polyline)
        "digraph { a [label=<<TABLE><TR><TD SIDES=\"lx\" BORDER=\"2\">x</TD></TR></TABLE>>]; }",
        // T8 weed F4: unknown attributes on <FONT>/<BR> warn through
        // doAttrs's fallthrough (with the standard continuation) —
        // htmllex.c:540-555/:583-586
        "digraph{a [label=<<TABLE><TR><TD><FONT FOO=\"1\">x</FONT></TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD><BR FOO=\"1\"/>x</TD></TR></TABLE>>]}",
        // the same fallthrough on <TABLE>/<TD>, echoing the attribute's raw
        // spelling (expat preserves case; the item tables are strcasecmp)
        "digraph{a [label=<<TABLE FOO=\"1\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD FOO=\"1\" BaR=\"2\">x</TD></TR></TABLE>>]}",
        // T8 weed F5: the expat element stack matches byte-exactly —
        // `<table>` is not closed by `</TABLE>` (the token dispatch stays
        // case-insensitive; only the stack is exact)
        "digraph{a [label=<<table><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a [label=<<TABLE><TR><TD>x</table>>]}",
        // an explicit `</HTML>` closes the artificial root, so the synthetic
        // end-of-input `</HTML>` feeds expat an empty stack — not
        // well-formed, with `</HTML></HTML>` as the token context
        "digraph{a [label=<<TABLE><TR><TD>x</TD></TR></TABLE></HTML>>]}",
        // T8 weed F6: the unknown-element diagnostics anchor to the expat
        // event — startElement at the `<` (line 1), the synthesized
        // endElement of `<GARBAGE/>` after the tag (line 2)
        "digraph{a [label=<<GARBAGE\n/>x>]}",
        "digraph{a [label=<<GARBAGE\n\n>x>]}",
        // the T_error token aborts the parse — the label fails (no text
        // drawn), the port must not re-enter the lexer past the dead unit
        "digraph{a [label=<<GARBAGE/>yy zz>]}",
        "digraph{a [label=<<TABLE><TR><TD><B><GARBAGE/>x</B></TD></TR></TABLE>>]}",
        // T8 weed F9: the unsupported charset warns once per graph at graph
        // init — for an html label and for a plain one alike
        "digraph{a [label=<<TABLE><TR><TD>x</TD></TR></TABLE>>]; charset=koi8}",
        "digraph{a [label=\"plain\"]; charset=koi8}",
        // an absent or EMPTY value is the utf-8 default, silently
        // (late_nnstring, utils.c:96-101)
        "digraph{a [label=\"plain\"]; charset=\"\"}",
        // T8 weed F8: the sizing warnings carry `rv = 1` into make_html_label,
        // so the `in label of` continuation follows them — table form, the
        // unspecified-dimensions form, the cell form (whose fixed box is the
        // WIDTH/HEIGHT), and a nested table body (whose cell warns too: the
        // image exemption does not apply)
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

/// DEV-023: every label and xlabel parses ONCE, at init, and its diagnostics
/// land where C raises them - `neato_init_node`/`neato_init_edge` for the
/// nop family (`layout/nop.rs` runs C's `common_init_node` and
/// `common_init_edge`), `dotinit` for dot - with the `in label of ...`
/// continuation and the recorded exit level.  The render-side re-parse stays
/// silent, so the block prints once.
///
/// A fatal parse also leaves the label unsized (`make_html_label` returns
/// before the size walk, htmltable.c:1886-1890), so a failing `xlabel` keeps
/// `dimen` zero, the placer never sets it, and nothing is drawn - the raw
/// source text must not reach the page.
#[test]
fn html_diagnostics_are_raised_at_init() {
    let Some(dot) = oracle() else {
        panic!("the reference build is required for this pin");
    };
    let cases: [&str; 14] = [
        // a node label, a bogus entity, an edge label / xlabel / head / tail
        "digraph{a[label=<<B>x</I>>]}",
        "digraph{a[label=<<TABLE TOOLTIP=\"a&bogus;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        "digraph{a->b[label=<<B>x</I>>]}",
        "digraph{a->b[xlabel=<<B>x</I>>]}",
        "digraph{a->b[headlabel=<<B>x</I>>]}",
        "digraph{a->b[taillabel=<<B>x</I>>]}",
        // the same edge label on a positioned graph (the layout succeeds)
        "digraph{node[pos=\"0,0!\"]; a->b[label=<<B>x</I>>]}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a->b[label=<<B>x</I>>]}",
        // a failing table xlabel (the fatal arm leaves nothing to draw)
        "digraph{a[xlabel=<<TABLE><TR><TD>x</TD></TR></TABLE>>]}",
        // a failing text xlabel, unpositioned and positioned, alone and
        // beside a valid table label and an edge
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


/// expat's encoding contract (htmllex.c:757, :1093-1102), pinned on raw
/// BYTES: the CLI projects one char per input byte, so a non-UTF-8 byte in an
/// HTML label must fail exactly as expat does.
///
/// * `charsetToStr` spells the Big5 case `"BIG-5"` (input.c:806-826) and the
///   reference build's expat registers its builtin as `"Big5"`, so the FIRST
///   `XML_Parse` answers `unknown encoding` before any element is seen.
/// * Under UTF-8 expat validates every unit: invalid sequences (a lone 0xFF,
///   an overlong C0 80, a lone continuation, a surrogate) are
///   `not well-formed (invalid token)`.
/// * An INCOMPLETE trailing sequence is carried across chunks (each unit is
///   an `isFinal=0` call) and only rejected by the artificial `</HTML>`
///   (`isFinal=1`), so the context reads `\xc3</HTML>`.
/// * ISO-8859-1 accepts every byte.
///
/// `-Tplain` is excluded: its label column prints a freed buffer (DEV-004).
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
        panic!("the reference build is required for this pin");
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
        ("cluster-label", b"digraph{subgraph cluster_x {label=<\xff>; a}}\n"),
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
