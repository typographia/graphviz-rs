//! The dot engine's `-Tplain` surface — oracle-required (RULEBOOK §7.6: the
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
#[test]
fn plain_dot_renders_the_placed_rows() {
    let Some(dot) = oracle() else {
        eprintln!(
            "SKIP plain_dot_c oracle check: cross-validate/ref-root/bin/dot missing \
             (build the C reference with cross-validate/build-ref.sh)"
        );
        return;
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
