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
/// The failing node `xlabel` on the dot engine (and on a positioned nop
/// graph) is NOT pinned here: C's `parseHTML` hands back the parser's partial
/// label and draws it, where the port falls back to the raw source text -
/// that half of DEV-023 stays open.
#[test]
fn html_diagnostics_are_raised_at_init() {
    let Some(dot) = oracle() else {
        panic!("the reference build is required for this pin");
    };
    let all = ["dot", "-Knop1", "-Knop2"];
    let nop = ["-Knop1", "-Knop2"];
    // (engines, source)
    let cases: [(&[&str], &str); 11] = [
        // a node label, a bogus entity, an edge label / xlabel / head / tail
        (
            &all,
            "digraph{a[label=<<B>x</I>>]}",
        ),
        (
            &all,
            "digraph{a[label=<<TABLE TOOLTIP=\"a&bogus;b\"><TR><TD>x</TD></TR></TABLE>>]}",
        ),
        (&all, "digraph{a->b[label=<<B>x</I>>]}"),
        (&all, "digraph{a->b[xlabel=<<B>x</I>>]}"),
        (&all, "digraph{a->b[headlabel=<<B>x</I>>]}"),
        (&all, "digraph{a->b[taillabel=<<B>x</I>>]}"),
        // the same edge label on a positioned graph (the layout succeeds)
        (
            &all,
            "digraph{node[pos=\"0,0!\"]; a->b[label=<<B>x</I>>]}",
        ),
        (
            &all,
            "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a->b[label=<<B>x</I>>]}",
        ),
        // a failing table xlabel (the fatal arm leaves nothing to draw)
        (
            &all,
            "digraph{a[xlabel=<<TABLE><TR><TD>x</TD></TR></TABLE>>]}",
        ),
        // a failing text xlabel: nop draws nothing for the unplaced record
        (&nop, "digraph{a[xlabel=<<B>x</I>>]}"),
        (&nop, "digraph{a[xlabel=<<B>x</I>>]; b}"),
    ];
    for (engines, src) in cases {
        for eng in engines {
            let args: Vec<&str> = if *eng == "dot" {
                vec!["-Tsvg"]
            } else {
                vec![eng, "-Tsvg"]
            };
            let ours = run_args(std::path::Path::new(env!("CARGO_BIN_EXE_dot")), &args, src);
            let theirs = run_args(&dot, &args, src);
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
