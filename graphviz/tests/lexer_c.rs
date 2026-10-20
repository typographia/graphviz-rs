//! Differential test of the DOT lexer ([`graphviz::cgraph::lexer`]) against
//! the reference build's scanner (`lib/cgraph/scan.c`, generated from the
//! drift-checked scan.l — see `cross-validate/SETUP.md`).
//!
//! The C side is the committed harness
//! `cross-validate/c_harness/scan_dump.c`: raw bytes in, the whole token
//! stream as ONE percent-escaped line out (`KW:graph`, `ATOM:<text>`,
//! `QATOM:<text>`, `EDGEOP`, `T<byte>`, `EOF`), then one `MSGW:`/`MSGE:` line
//! per captured agerr message. Single-line escaped serialization is the fix
//! for the earlier /tmp harness's blank-line blind spot: a token holding a
//! newline, an empty qstring or a high byte cannot collapse into a blank or
//! ambiguous line, so the comparator drops nothing.
//!
//! The port maps its richer token set onto that vocabulary (`Tok::Id`
//! keywords → `KW:…`, `Tok::Id`/`Tok::Num` raw texts → `ATOM:…`,
//! `Tok::Str`/`Tok::Html` → `QATOM:…` — the C scanner does not distinguish
//! those pairs; the distinctions are the port's own and covered by its unit
//! tests). Warning texts compare byte for byte, trailing newline included.
//!
//! Domain boundary (skipped, with a count asserted small): inputs where the
//! port's lexer *errors* — bytes with no scan.l rule (C hands them to its
//! parser as `T<byte>` and errors there) and unterminated strings/comments
//! (C's raw scanner just ends). Both are parser-level seams the port folds
//! into the lexer; they are pinned by `tests/parser.rs`, not here.
//!
//! Build inputs for the harness: the whole corpus plus deterministic fuzz.
//! The harness needs `cc`, the 16.1.0 worktree and the installed reference
//! root; when any of them is missing the suite skips with a notice, and a
//! compiler that FAILS to build the harness is a hard error (the fmt_c
//! convention).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use graphviz::cgraph::lexer::{EdgeOp, Lexer, Tok};

// ---------------------------------------------------------------------------
// harness build
// ---------------------------------------------------------------------------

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
            // ref-root is gitignored; the worktree only carries the symlink,
            // whose target lives in the main checkout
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

/// Runs the C harness over raw input bytes: the token line plus one `MSG`
/// line per agerr message, exactly as scan_dump prints them.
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

// ---------------------------------------------------------------------------
// the port's dump
// ---------------------------------------------------------------------------

/// scan.l's keyword rules — generated with `--case-insensitive`, so the match
/// is ASCII-case-insensitive while the token text keeps its case (the dump
/// prints the keyword's LOWERCASE spelling, which is also what the canonical
/// writer prints).
const KEYWORDS: [&str; 6] = ["graph", "digraph", "node", "edge", "subgraph", "strict"];

/// Percent-escaping, matching scan_dump.c's `dump_text` byte for byte. The
/// port's token texts hold the P13 projection — one char per raw input byte —
/// so the inverse projection (each char back to its byte) is what the
/// reference scanner copied. `None` marks the lossy marker U+FFFD: the token
/// text came from bytes that were *not* a whole UTF-8 sequence (possible when
/// `yyless`' one-byte cut splits one — the scanner is byte-oriented and the
/// port's is not), C echoes those bytes raw and the port has no byte-for-byte
/// model for them, so the case is not comparable.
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

/// Lexes the projected input into scan_dump's line format: the token line
/// plus the lexer's warnings as `MSGW:` lines. `Ok(None)` marks the
/// not-comparable domain (lossy-decoded token text); `Err` the lexer-error
/// boundary (see the module docs).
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
        // `None` text (keywords, punctuation) has nothing to escape; `esc`
        // returning `None` is the lossy-decoded token marker
        let escaped = match text.map(esc) {
            None => String::new(),
            Some(None) => return Ok(None), // lossy-decoded: not comparable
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

/// Compares one case: `Ok(false)` when the case hit the documented domain
/// boundary and was skipped, `Ok(true)` when compared.
fn compare(input: &[u8]) -> Result<bool, String> {
    let projected: String = input.iter().map(|&b| b as char).collect();
    let mine = match rs_dump(&projected) {
        Ok(Some(mine)) => mine,
        Ok(None) => return Ok(false), // lossy-decoded token: not comparable
        Err(_) => return Ok(false),   // domain boundary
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

// ---------------------------------------------------------------------------
// corpus + fuzz
// ---------------------------------------------------------------------------

/// The corpus through the lexer, both sides. A divergence here is a parse-
/// visible bug the canon gate could mask (the writer would have to reprint
/// the same wrong bytes).
#[test]
fn corpus_lexes_identically_to_the_reference_scanner() {
    if harness().is_none() {
        return; // skip notice already printed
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

// ---------------------------------------------------------------------------
// the fuzz generator
// ---------------------------------------------------------------------------

/// Deterministic linear congruential generator (same constants as fmt_c.rs).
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

/// The pieces inputs are composed of. Every rule of scan.l is reachable:
/// keywords (fixing the edgeop context), names with high bytes, the chkNum
/// traps (`12.5x`, `1.2.3`), strings with every escape shape, nested html,
/// all three comment forms, `#line` directives (which rename the input for
/// the chkNum warning), the BOM, the `@` sentinel, and the punctuation the
/// `.` rule passes through.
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

/// The boundary pieces — where the two sides cannot be compared at the lexer
/// level (the port folds the parser's error into the lexer; the raw C
/// scanner hands the byte back or just ends). Bytes with no scan.l rule
/// (`(`, `)`, …) and the unterminated string/comment/html states. Kept in
/// the mix at a low rate so the skip path stays exercised without
/// dominating it.
const BOUNDARY: &[&str] = &["(\"unterminated", "<open", "/* open", "()"];

/// One composed case as raw input bytes: the pieces are spelled in
/// projection characters (one char = one input byte, P13's inverse).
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

/// Deterministic fuzz over the composed pieces: the port's token stream and
/// warnings must equal the reference scanner's, byte for byte.
#[test]
fn fuzzed_inputs_lex_identically_to_the_reference_scanner() {
    fuzz_sweep(300);
}

/// The deep sweep (`cargo test -- --ignored`): same generator, more cases.
#[test]
#[ignore = "several thousand differential comparisons; run before releases"]
fn fuzzed_inputs_lex_identically_deep_sweep() {
    // RULEBOOK 7.6: an `#[ignore]`d oracle-required test must panic when the
    // oracle is absent. The shallow twin above may skip (the suite stays
    // useful without a C compiler); this deep leg may not.
    assert!(
        harness().is_some(),
        "the deep lexer sweep is oracle-required: scan_dump.c needs a C compiler and the C checkout (GV_C_REF)"
    );
    fuzz_sweep(5_000);
}

fn fuzz_sweep(cases: usize) {
    if harness().is_none() {
        return; // skip notice already printed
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
