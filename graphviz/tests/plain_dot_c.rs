//! The dot engine's `-Tplain` surface — oracle-required (RULEBOOK §7.6: the
//! pins panic when the reference build is absent).
//!
//! # Current state (T7a-2 handback)
//!
//! `write_plain` (output.c:112-211) is engine-blind and the port feeds it
//! from the nop pipeline only; a dot run's placed rows
//! ([`graphviz::cgraph::model::Layout::pos`]/`splines`/label positions) do
//! not reach it yet.  Until T7a-2 the port printed the *degenerate page*
//! (`graph 1 0 0`, every node at `0 0`) where C prints the laid-out page —
//! silently wrong bytes.  The surface is now the P24 loud boundary
//! (RULEBOOK §0.5): a placed run's `-Tplain` exits 1 with zero stdout and a
//! message naming the feature, instead of publishing a page that was never
//! laid out.  Feeding the placed rows into the nop-shaped model (the
//! emit-side twin of the nop `build`, the same `write_plain` printer) is
//! the open work package this pin tracks; the -Tdot and -Tsvg dot surfaces
//! are gated live (`tests/cross_validate.rs` dot mode and the svg-dot
//! sweep).

use std::process::{Command, Stdio};

fn oracle() -> Option<std::path::PathBuf> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [manifest.join(".."), manifest.join("../../../..")] {
        let p = root.join("cross-validate/ref-root/bin/dot");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn run(dot: &std::path::Path, args: &[&str], src: &str) -> std::process::Output {
    let mut child = Command::new(dot)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .expect("piped")
        .write_all(src.as_bytes())
        .ok();
    child.wait_with_output().expect("wait")
}

/// The oracle renders the laid-out page; the port refuses loudly (P24):
/// exit 1, zero stdout bytes, a stderr message naming the gap.
#[test]
fn plain_dot_renders_the_placed_rows() {
    // T8 (Part E): the dot pipeline's -Tplain page consumes the PLACED rows
    // (ND_coord/ED_spl/the label positions), replacing the P24 refusal this
    // pin used to assert.  Byte-exact against the reference.
    let Some(dot) = oracle() else {
        panic!("the reference build is required for this pin");
    };
    let cases = [
        "digraph{a->b [label=\"xy\"]}".to_string(),
        "digraph{a->b; a->c}".to_string(),
        "digraph{a [label=\"x\"] b [label=\"y\"] a->b}".to_string(),
        "digraph{a->b [xlabel=\"xl\"]}".to_string(),
        "digraph{a [shape=box style=filled fillcolor=red]; a -> b [style=dotted]}".to_string(),
    ];
    for src in &cases {
        let mine = run(
            std::path::Path::new(env!("CARGO_BIN_EXE_dot")),
            &["-Tplain"],
            src,
        );
        let theirs = run(&dot, &["-Tplain"], src);
        assert_eq!(mine.status.code(), Some(0), "{src}");
        assert_eq!(
            String::from_utf8_lossy(&mine.stdout),
            String::from_utf8_lossy(&theirs.stdout),
            "{src}"
        );
        assert_eq!(
            String::from_utf8_lossy(&mine.stderr),
            String::from_utf8_lossy(&theirs.stderr),
            "{src}"
        );
    }
}