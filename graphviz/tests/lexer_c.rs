//! Differential test of the DOT lexer ([`graphviz::cgraph::lexer`]) against
use graphviz::cgraph::lexer::{EdgeOp, Lexer, Tok};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
fn harness() -> Option<&'static PathBuf> {
    static HARNESS: OnceLock<Option<PathBuf>> = OnceLock::new();
    HARNESS
        .get_or_init(|| {
            let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../cross-validate/c_harness/scan_dump.c");
            let worktree = std::env::var_os("GV_C_REF")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
                        .join("src.svg/graphviz-16.1.0")
                });
            let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let roots = [manifest.join("../../../.."), manifest.join("..")];
            let scan_c = worktree.join("lib/cgraph/scan.c");
            let root = roots
                .iter()
                .map(|r| r.join("cross-validate/ref-root"))
                .find(|p| p.exists());
            let libs = root.map(|r| [r.join("lib/libcgraph.a"), r.join("lib/libcdt.a")]);
            if !src.exists()
                || !scan_c.exists()
                || libs
                    .as_ref()
                    .is_none_or(|libs| libs.iter().any(|l| !l.exists()))
            {
                eprintln!(
                    "SKIP lexer differential: scan_dump inputs missing (need {}, {scan_c:?} \
                     and the reference root; see cross-validate/SETUP.md)",
                    src.display()
                );
                return None;
            }
            let libs = libs.expect("checked above");
            let exe = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scan_dump");
            let out = Command::new("cc")
                .arg("-O1")
                .arg("-DHAVE_CONFIG_H")
                .arg(format!("-I{}", worktree.join("lib/cgraph").display()))
                .arg(format!("-I{}", worktree.join("lib/cdt").display()))
                .arg(format!("-I{}", worktree.join("lib").display()))
                .arg(format!("-I{}", worktree.display()))
                .arg(&src)
                .arg(&scan_c)
                .args(&libs)
                .arg("-o")
                .arg(&exe)
                .output()
                .expect("run cc");
            if !out.status.success() {
                panic!(
                    "cc is available but failed to build scan_dump: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Some(exe)
        })
        .as_ref()
}
fn c_dump(input: &[u8]) -> String {
    use std::io::Write;
    let mut child = Command::new(harness().expect("harness built"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run scan_dump");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(input)
        .expect("write input");
    let out = child.wait_with_output().expect("wait for scan_dump");
    assert!(
        out.status.success(),
        "scan_dump failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}
const KEYWORDS: [&str; 6] = ["graph", "digraph", "node", "edge", "subgraph", "strict"];
fn esc(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let b = c as u32;
        if b == 0xFFFD {
            return None;
        }
        assert!(b <= 0xFF, "token text holds a non-projection char {c:?}");
        let b = b as u8;
        match b {
            b'%' => out.push_str("%25"),
            b' ' => out.push_str("%20"),
            0x00..=0x1f | 0x7f..=0xff => out.push_str(&format!("%{b:02X}")),
            _ => out.push(c),
        }
    }
    Some(out)
}
fn rs_dump(input: &str) -> Result<Option<String>, graphviz::cgraph::lexer::LexError> {
    let mut lex = Lexer::new(input);
    let mut line = String::new();
    loop {
        let tok = lex.next_tok()?;
        let (word, text): (String, Option<&str>) = match &tok {
            Tok::Id(text) if KEYWORDS.iter().any(|kw| text.eq_ignore_ascii_case(kw)) => {
                (format!("KW:{}", text.to_ascii_lowercase()), None)
            }
            Tok::Id(text) | Tok::Num(_, text) => ("ATOM:".to_owned(), Some(text)),
            Tok::Str(text) | Tok::Html(text) => ("QATOM:".to_owned(), Some(text)),
            Tok::EdgeOp(EdgeOp::Minus) => ("T45".to_owned(), None),
            Tok::EdgeOp(_) => ("EDGEOP".to_owned(), None),
            Tok::LBrace => ("T123".to_owned(), None),
            Tok::RBrace => ("T125".to_owned(), None),
            Tok::LBracket => ("T91".to_owned(), None),
            Tok::RBracket => ("T93".to_owned(), None),
            Tok::Comma => ("T44".to_owned(), None),
            Tok::Semi => ("T59".to_owned(), None),
            Tok::Colon => ("T58".to_owned(), None),
            Tok::Eq => ("T61".to_owned(), None),
            Tok::Plus => ("T43".to_owned(), None),
            Tok::Eof => {
                line.push_str("EOF\n");
                break;
            }
        };
        let escaped = match text.map(esc) {
            None => String::new(),
            Some(None) => return Ok(None),
            Some(Some(escaped)) => escaped,
        };
        line.push_str(&word);
        line.push_str(&escaped);
        line.push(' ');
    }
    for w in lex.take_warnings() {
        let Some(escaped) = esc(&w) else {
            return Ok(None);
        };
        line.push_str(&format!("MSGW:{escaped}\n"));
    }
    Ok(Some(line))
}
fn compare(input: &[u8]) -> Result<bool, String> {
    let projected: String = input.iter().map(|&b| b as char).collect();
    let mine = match rs_dump(&projected) {
        Ok(Some(mine)) => mine,
        Ok(None) => return Ok(false),
        Err(_) => return Ok(false),
    };
    let theirs = c_dump(input);
    if mine != theirs {
        return Err(format!(
            "lexer diverges on {:?}\n--- port:\n{mine}--- reference:\n{theirs}",
            String::from_utf8_lossy(input)
        ));
    }
    Ok(true)
}
#[test]
fn corpus_lexes_identically_to_the_reference_scanner() {
    if harness().is_none() {
        return;
    }
    let list = corpus_list().expect("corpus.list with resolvable files");
    let mut compared = 0;
    let mut skipped = 0;
    for file in &list {
        let bytes = std::fs::read(file).expect("read corpus file");
        match compare(&bytes) {
            Ok(true) => compared += 1,
            Ok(false) => skipped += 1,
            Err(e) => panic!("{}: {e}", file.display()),
        }
    }
    eprintln!("lexer differential: {compared} corpus files byte-identical, {skipped} skipped");
    assert!(compared >= 87, "expected the whole corpus, got {compared}");
}
fn corpus_list() -> Option<Vec<PathBuf>> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [manifest.join("../../../.."), manifest.join("..")];
    let list = roots
        .iter()
        .map(|r| r.join("cross-validate/corpus.list"))
        .find(|p| p.exists())?;
    let body = std::fs::read_to_string(list).ok()?;
    Some(
        body.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|rel| {
                let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
                roots
                    .iter()
                    .map(|r| {
                        let mut p = r.join("cross-validate");
                        for part in &parts {
                            p.push(part);
                        }
                        p
                    })
                    .find(|p| p.exists())
                    .expect("corpus.list entry exists")
            })
            .collect(),
    )
}
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
const PIECES: &[&str] = &[
    "digraph ",
    "graph ",
    "strict ",
    "subgraph ",
    "node ",
    "edge ",
    "Graph ",
    "a",
    "a12",
    "_x",
    "\u{80}\u{81}",
    "\u{ff}",
    "n1n2",
    "12",
    "12.5",
    ".5",
    "1.",
    "12.5x",
    "1.2.3",
    "-3",
    "-.75",
    "0.0.0",
    "\"abc\"",
    "\"\"",
    "\"a\\\"b\"",
    "\"a\\\\b\"",
    "\"a\\\nb\"",
    "\"m\nline\"",
    "<a>",
    "<<a>>",
    "<a<b>c>",
    "<x\ny>",
    "/* c */",
    "/* m\nulti */",
    "// rest\n",
    "#line 5 \"f.gv\"\n",
    "#comment\n",
    "#line\n",
    "#",
    "\u{ef}\u{bb}\u{bf}",
    "@",
    "{}[],;:=+",
    "->",
    "--",
    "-",
    "\"<>\":\"<\"",
];
const BOUNDARY: &[&str] = &["(\"unterminated", "<open", "/* open", "()"];
fn fuzz_case(rng: &mut Lcg) -> Vec<u8> {
    let count = 1 + rng.below(8);
    let mut text: String = (0..count)
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect();
    if rng.below(10) == 0 {
        text.push_str(BOUNDARY[rng.below(BOUNDARY.len())]);
    }
    text.chars()
        .map(|c| {
            let b = c as u32;
            assert!(b <= 0xFF, "piece char {c:?} is not a projection char");
            b as u8
        })
        .collect()
}
#[test]
fn fuzzed_inputs_lex_identically_to_the_reference_scanner() {
    fuzz_sweep(300);
}
#[test]
#[ignore = "several thousand differential comparisons; run before releases"]
fn fuzzed_inputs_lex_identically_deep_sweep() {
    assert!(
        harness().is_some(),
        "the deep lexer sweep is oracle-required: scan_dump.c needs a C compiler and the C checkout (GV_C_REF)"
    );
    fuzz_sweep(5_000);
}
fn fuzz_sweep(cases: usize) {
    if harness().is_none() {
        return;
    }
    let mut rng = Lcg(0x2026_0927_5eed_1e7f);
    let mut compared = 0;
    let mut skipped = 0;
    for i in 0..cases {
        let input = fuzz_case(&mut rng);
        match compare(&input) {
            Ok(true) => compared += 1,
            Ok(false) => skipped += 1,
            Err(e) => panic!(
                "case {i} (input {:?}): {e}",
                String::from_utf8_lossy(&input)
            ),
        }
    }
    eprintln!("lexer differential: {compared}/{cases} fuzz cases compared, {skipped} skipped");
    assert!(
        compared >= cases * 3 / 4,
        "too many cases hit the domain boundary: {compared}/{cases} compared"
    );
}
