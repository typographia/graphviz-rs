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
fn plain_dot_refuses_loudly_where_the_oracle_renders() {
    let Some(dot) = oracle() else {
        panic!("the reference build is required for this pin");
    };
    let cases = [
        "digraph{a->b [label=\"xy\"]}".to_string(),
        "digraph{a->b; a->c}".to_string(),
    ];
    for src in &cases {
        // CARGO_BIN_EXE_dot is the integration-test binary for the `dot`
        // bin target (the current_exe().parent() walk missed it: the test
        // binary and the bins share target/<profile>/ but the name differs)
        let mine = run(
            std::path::Path::new(env!("CARGO_BIN_EXE_dot")),
            &["-Tplain"],
            src,
        );
        let theirs = run(&dot, &["-Tplain"], src);
        // the oracle's page is the truth this surface is not allowed to
        // approximate silently
        assert!(
            !theirs.stdout.is_empty(),
            "{src}: reference produced a plain page"
        );
        assert_eq!(
            mine.status.code(),
            Some(1),
            "{src}: dot -Tplain must exit 1 on the P24 boundary (stderr: {})",
            String::from_utf8_lossy(&mine.stderr)
        );
        assert!(
            mine.stdout.is_empty(),
            "{src}: the refusal must publish zero stdout bytes, got {:?}",
            String::from_utf8_lossy(&mine.stdout)
        );
        let stderr = String::from_utf8_lossy(&mine.stderr);
        assert!(
            stderr.contains("not ported"),
            "{src}: the refusal must name the unported feature, got: {stderr}"
        );
    }
}
