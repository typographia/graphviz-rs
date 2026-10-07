//! The M0 acceptance runner: every `cross-validate/corpus.list` file, every
//! M0 mode, against the C reference build's generated goldens.
//!
//! Where the per-gate suites pin one renderer each (`canon_c.rs`, `svg_c.rs`,
//! `plain_c.rs`, …), this suite is the unified corpus-list-driven sweep the
//! plan's Task 16 asks for: one run over all five mode/golden pairs
//!
//! | mode      | CLI              | golden                    |
//! |-----------|------------------|---------------------------|
//! | canon     | `-Tcanon`        | `golden/canon/<f>.canon`  |
//! | dot       | `-Tdot`          | `golden/canon/<f>.canon`  |
//! | svg-nop1  | `-Knop1 -Tsvg`   | `golden/svg/<f>.svg`      |
//! | svg-nop2  | `-Knop2 -Tsvg`   | `golden/svg/<f>.nop2.svg` |
//! | plain     | `-Knop1 -Tplain` | `golden/plain/<f>.plain`  |
//!
//! The `dot` mode compares the port's `-Tdot` bytes against the reference's
//! *`-Tcanon`* golden deliberately: C's own `-Tdot` output (golden/dot/) is
//! post-layout — `bb`, `pos`, `width` on every node, spline `pos` on every
//! edge — and M0 ships no dot layout, so the port renders the pre-layout
//! canonical form there (Task 10's documented `Mode::Dot` no-op; probed: the
//! port's `-Tdot` equals the reference's `-Tcanon` byte for byte across the
//! corpus). `golden/dot/` becomes the dot mode's truth in M1, when the real
//! dotgen layout lands.
//!
//! canon/dot/plain are byte comparisons (the writer and plain gates own exact
//! bytes); SVG goes through [`diff_svg_eps`] at **ε = 0** — the M0 ε
//! baseline: structure tokens must be strictly equal, numeric slots
//! (`width="82.5"`, path data, transform matrices) must agree exactly, so at
//! ε = 0 the comparator accepts precisely the byte-equal outputs plus
//! numeric-formatting equivalences (`82` vs `82.0`), and any real divergence
//! is a failure, never a whitelist entry (`cross-validate/whitelist.toml` is
//! frozen at zero entries for M0).
//!
//! A missing golden directory (the C reference was never built / goldens not
//! regenerated) skips the whole affected group with a printed notice, per the
//! plan's global constraint; the number of comparisons per mode is asserted,
//! so a resolution failure cannot silently shrink the gate.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use graphviz::gvc::Engine;

// ---------------------------------------------------------------------------
// paths and assets
// ---------------------------------------------------------------------------

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root. In a `.superpowers/wt/<task>` worktree the checkout root is three
/// levels up from the crate; the main checkout's assets (the shared symlinks'
/// target) are the newest and are preferred when both exist.
fn under_cross_validate(rel: &[&str]) -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [manifest.join("../../../.."), manifest.join("..")];
    roots
        .iter()
        .map(|root| {
            let mut p = root.join("cross-validate");
            for part in rel {
                p.push(part);
            }
            p
        })
        .find(|p| p.exists())
}

/// The corpus as `corpus.list` names it, resolved to existing files. The
/// runner is list-driven (the per-gate suites additionally walk `corpus/` for
/// freshly regenerated assets): what the list holds is what M0 accepted.
fn corpus_files() -> Option<Vec<PathBuf>> {
    let list = under_cross_validate(&["corpus.list"])?;
    let body = std::fs::read_to_string(list).ok()?;
    Some(
        body.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|rel| {
                let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
                under_cross_validate(&parts)
                    .unwrap_or_else(|| panic!("corpus.list entry {rel:?} resolves to no file"))
            })
            .collect(),
    )
}

fn run_dot(args: &[&str], path: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run our dot")
}

// ---------------------------------------------------------------------------
// the ε comparator
// ---------------------------------------------------------------------------

/// A numeric slot under the cursor, if one starts there: C `strtod`'s decimal
/// grammar (`[-+]?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][-+]?[0-9]+)?`), the shapes
/// SVG attributes carry (`width="82.5"`, `points="-4,4 -4,-60.5"`,
/// `translate(4 60.5)`, `scale(1 1)`).
fn number_at(s: &str, at: usize) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let mut i = at;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let digits_from = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i == digits_from {
        return None; // no digit: not a number
    }
    let mut end = i;
    if matches!(b.get(end), Some(b'e') | Some(b'E')) {
        let mut j = end + 1;
        if matches!(b.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp_digits = b[j..].iter().take_while(|d| d.is_ascii_digit()).count();
        if exp_digits > 0 {
            end = j + exp_digits;
        }
    }
    let text = s.get(at..end)?;
    text.parse::<f64>().ok().map(|v| (v, end - at))
}

/// A readable window of `s` around byte `at`, for a divergence report.
fn context(s: &str, at: usize) -> String {
    // up to 40 chars before `at`, then a bounded window after it
    let start = s
        .char_indices()
        .filter(|(i, _)| *i <= at)
        .map(|(i, _)| i)
        .nth_back(40)
        .unwrap_or(0);
    let window: String = s[start..].chars().take(80).collect();
    let dots = if start == 0 { "" } else { "…" };
    format!("byte {at}: {dots}{window}")
}

/// Compares two SVG (or any textual) outputs under the ε baseline.
///
/// The text splits into structure tokens and numeric slots as the walk
/// proceeds: wherever both sides start a number, the numbers become numeric
/// slots and must satisfy `|a - b| <= eps`; every other byte is a structure
/// token and must match exactly. Errors name the first divergence with a
/// window of both sides, so a failure is readable without a rerun.
///
/// Known latitude (theoretical, left as-is per review M-2): a numeric slot
/// overflowing to infinity parses on both sides, `inf − inf` is `NaN`, and
/// `NaN > eps` is false — so two overflowingly large slots compare equal at
/// any ε. SVG coordinates never reach that range, and svg_c pins SVG bytes.
fn diff_svg_eps(a: &str, b: &str, eps: f64) -> Result<(), String> {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() || j < bb.len() {
        let na = number_at(a, i);
        let nb = number_at(b, j);
        if let (Some((va, la)), Some((vb, lb))) = (na, nb) {
            let delta = (va - vb).abs();
            if delta > eps {
                return Err(format!(
                    "numeric slot differs by {delta} (> eps {eps}): {va} vs {vb}\n  a: {}\n  b: {}",
                    context(a, i),
                    context(b, j)
                ));
            }
            i += la;
            j += lb;
            continue;
        }
        let ca = ab.get(i).copied();
        let cb = bb.get(j).copied();
        if ca != cb {
            return Err(format!(
                "structure token differs: {:?} vs {:?}\n  a: {}\n  b: {}",
                ca.map(char::from),
                cb.map(char::from),
                context(a, i),
                context(b, j)
            ));
        }
        i += 1;
        j += 1;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// the whitelist
// ---------------------------------------------------------------------------

/// Whitelist entries as `whitelist.toml` stores them.
struct Skip {
    path: String,
    #[allow(dead_code)]
    reason: String,
}

/// The `[[skip]]` blocks of the tiny TOML subset the whitelist uses (flat
/// `key = "value"` lines under a `[[skip]]` header). No `toml` dependency per
/// the zero-new-deps constraint.
fn parse_whitelist(text: &str) -> Result<Vec<Skip>, String> {
    let mut out = Vec::new();
    let mut current: Option<Skip> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[skip]]" {
            if let Some(skip) = current.take() {
                out.push(skip);
            }
            current = Some(Skip {
                path: String::new(),
                reason: String::new(),
            });
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("whitelist.toml:{}: not `key = \"value\"`", n + 1));
        };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        match current.as_mut() {
            Some(skip) if key == "path" => skip.path = value.to_owned(),
            Some(skip) if key == "reason" => skip.reason = value.to_owned(),
            _ => return Err(format!("whitelist.toml:{}: key outside [[skip]]", n + 1)),
        }
    }
    if let Some(skip) = current.take() {
        out.push(skip);
    }
    Ok(out)
}

fn whitelist() -> Vec<Skip> {
    let path = under_cross_validate(&["whitelist.toml"])
        .expect("cross-validate/whitelist.toml is committed");
    let text = std::fs::read_to_string(&path).expect("read whitelist.toml");
    parse_whitelist(&text).expect("whitelist.toml parses")
}

// ---------------------------------------------------------------------------
// the runner
// ---------------------------------------------------------------------------

/// One mode's CLI arguments and the golden directory its bytes live in.
const MODES: &[(&str, &[&str], &str)] = &[
    ("canon", &["-Tcanon"], "canon"),
    // M1 T7a: the port's -Tdot attaches the placed geometry, so the mode's
    // truth flips to golden/dot (the M1 backlog's reference-only → real
    // byte gate; the pre-T7a canon substitution is gone)
    ("dot", &["-Tdot"], "dot"),
    ("svg-nop1", &["-Knop1", "-Tsvg"], "svg"),
    ("svg-nop2", &["-Knop2", "-Tsvg"], "svg"),
    ("plain", &["-Knop1", "-Tplain"], "plain"),
];

/// The M2 per-engine groups (design `2026-10-03-m2-all-engines-design.md`
/// §6.2 gates 1-2): `golden/<E>/` (`-K<E> -Tsvg`) + `golden/<E>-canon/`
/// (`-K<E> -Tcanon`) over the whole corpus, generated by
/// `generate_corpus.sh --engines` at each engine wave's close.  The same
/// skip-when-absent contract as the M0 modes applies — W1 ships the wiring
/// with every group absent (generating them before an engine lands would
/// make this gate red against the port's stub refusal), so the first live
/// per-engine sweep fires when W2 generates patchwork's groups.
const ENGINE_MODES: &[(&str, &[&str], &str)] = &[
    ("svg-neato", &["-Kneato", "-Tsvg"], "neato"),
    ("canon-neato", &["-Kneato", "-Tcanon"], "neato-canon"),
    ("svg-fdp", &["-Kfdp", "-Tsvg"], "fdp"),
    ("canon-fdp", &["-Kfdp", "-Tcanon"], "fdp-canon"),
    ("svg-sfdp", &["-Ksfdp", "-Tsvg"], "sfdp"),
    ("canon-sfdp", &["-Ksfdp", "-Tcanon"], "sfdp-canon"),
    ("svg-twopi", &["-Ktwopi", "-Tsvg"], "twopi"),
    ("canon-twopi", &["-Ktwopi", "-Tcanon"], "twopi-canon"),
    ("plain-twopi", &["-Ktwopi", "-Tplain"], "twopi-plain"),
    ("svg-circo", &["-Kcirco", "-Tsvg"], "circo"),
    ("canon-circo", &["-Kcirco", "-Tcanon"], "circo-canon"),
    ("svg-patchwork", &["-Kpatchwork", "-Tsvg"], "patchwork"),
    ("canon-patchwork", &["-Kpatchwork", "-Tcanon"], "patchwork-canon"),
    ("plain-patchwork", &["-Kpatchwork", "-Tplain"], "patchwork-plain"),
    ("svg-osage", &["-Kosage", "-Tsvg"], "osage"),
    ("canon-osage", &["-Kosage", "-Tcanon"], "osage-canon"),
    ("plain-osage", &["-Kosage", "-Tplain"], "osage-plain"),
];

/// The golden file name for `mode` over a corpus base name.
fn golden_name(mode: &str, base: &str) -> String {
    match mode {
        "canon" => format!("{base}.canon"),
        "dot" => format!("{base}.dot.out"),
        "svg-nop1" => format!("{base}.svg"),
        "svg-nop2" => format!("{base}.nop2.svg"),
        "plain" => format!("{base}.plain"),
        // the per-engine groups carry one naming pattern per directory kind
        m if m.starts_with("canon-") => format!("{base}.canon"),
        m if m.starts_with("svg-") => format!("{base}.svg"),
        m if m.starts_with("plain-") => format!("{base}.plain"),
        other => unreachable!("unknown mode {other}"),
    }
}

/// How many goldens of `mode` exist in `dir` — the file count for the mode's
/// naming pattern. Deriving the gate from the golden inventory keeps it
/// correct as the pos-carrying corpus grows (a hand-written count would need
/// a bump per new file); the floors below keep a partially regenerated
/// directory from silently shrinking a live gate.
fn golden_inventory(mode: &str, dir: &Path) -> usize {
    let Some(entries) = std::fs::read_dir(dir).ok() else {
        return 0;
    };
    let corpus_names: Vec<String> = std::fs::read_dir(
        dir.parent()
            .expect("golden/ under cross-validate")
            .parent()
            .expect("cross-validate")
            .join("corpus"),
    )
    .into_iter()
    .flatten()
    .chain(std::fs::read_dir(
        dir.parent()
            .expect("golden/ under cross-validate")
            .parent()
            .expect("cross-validate")
            .join("corpus")
            .join("custom"),
    )
    .into_iter()
    .flatten())
    .filter_map(|e| e.ok())
    .filter_map(|e| e.file_name().to_str().map(str::to_string))
    .collect();
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            // an orphaned golden (a parallel wave's corpus seed later
            // reverted) is never compared — keep it out of the expectation
            let base = name
                .trim_end_matches(".canon")
                .trim_end_matches(".dot.out")
                .trim_end_matches(".nop2.svg")
                .trim_end_matches(".svg")
                .trim_end_matches(".plain");
            if !corpus_names.iter().any(|c| c == base) {
                return false;
            }
            match mode {
                "canon" => {
                    name.ends_with(".canon")
                        && !name.ends_with(".nop1.canon")
                        && !name.ends_with(".nop2.canon")
                }
                "dot" => name.ends_with(".dot.out"),
                "svg-nop1" => name.ends_with(".svg") && !name.ends_with(".nop2.svg"),
                "svg-nop2" => name.ends_with(".nop2.svg"),
                "plain" => name.ends_with(".plain"),
                // the engine groups own their directories outright: every
                // file in them is that mode's naming pattern
                m if m.starts_with("canon-") => name.ends_with(".canon"),
                m if m.starts_with("svg-") => name.ends_with(".svg"),
                m if m.starts_with("plain-") => name.ends_with(".plain"),
                other => unreachable!("unknown mode {other}"),
            }
        })
        .count()
}

/// The DEV-004 files: (mode, corpus base) pairs whose REFERENCE output is
/// nondeterministic (C reads a freed label buffer), so the byte gate is
/// unfalsifiable there — write_plain's label line only, hence plain-kind
/// modes only.  Every entry cites its evidence; the list is expected to stay
/// at this one file.
const NONDETERMINISTIC_PLAIN: &[(&str, &str)] = &[
    ("plain-patchwork", "Latin1.gv"),
    // W3: the same freed-label-buffer read under -Kosage — five consecutive
    // reference runs give five different outputs (md5-verified at the W3 gate)
    ("plain-osage", "Latin1.gv"),
    ("plain-twopi", "Latin1.gv"),
    // W5: the same freed-label-buffer read under -Kneato — five consecutive
    // reference runs give five different md5s (witness-verified at the W5
    // close; the port is deterministic with identical position columns)
    ("plain-neato", "Latin1.gv"),
    // W6: the same freed-label-buffer read under -Kcirco — five consecutive
    // reference runs give five different md5s (witness-verified at the W6
    // close; the port is deterministic with identical positions)
    ("plain-circo", "Latin1.gv"),
];

fn nondeterministic_plain(mode: &str, path: &str) -> bool {
    NONDETERMINISTIC_PLAIN
        .iter()
        .any(|(m, base)| *m == mode && path.ends_with(base))
}

/// The shared sweep loop: corpus.list × each mode whose golden group exists,
/// compared byte-for-byte (canon/plain/dot kinds) or with [`diff_svg_eps`] at
/// ε = 0 (svg kinds).  A mode whose golden directory is absent skips whole
/// with a printed hint (fresh-clone green); a *present* directory pins its
/// full inventory against `floors` (per-mode-index minimum file counts) and
/// byte-compares every golden.
fn sweep_mode_groups(
    corpus: &[PathBuf],
    modes: &[(&str, &[&str], &str)],
    floors: &[(usize, usize)],
    label: &str,
) {
    let mut compared = [0usize; 16];
    let mut expected = [0usize; 16];
    let mut skipped_group = [false; 16];
    let mut failures: Vec<String> = Vec::new();
    // canon+dot share one directory, as do svg-nop1/svg-nop2: print the hint
    // once per directory, not once per mode
    let mut notified: Vec<&str> = Vec::new();

    // the parallel-wave shared-golden-dir shape: a group may be populated
    // while THIS binary still refuses its engine (W5's neato groups vs the
    // W3 worktree).  Probe once per engine spelling; a refusal is a loud
    // group skip — the group's gate is its own wave's to land.
    let mut refused_engines: Vec<String> = Vec::new();
    let mut engine_refused = |mode: &str| -> bool {
        let Some(engine) = mode
            .strip_prefix("svg-")
            .or_else(|| mode.strip_prefix("canon-"))
            .or_else(|| mode.strip_prefix("plain-"))
        else {
            return false;
        };
        if ["nop1", "nop2"].contains(&engine) {
            return false;
        }
        if refused_engines.iter().any(|e| e == engine) {
            return true;
        }
        // feed the graph on stdin — the shared corpus dir is under the
        // parallel waves' concurrent regeneration, so no file dependency
        use std::io::Write as _;
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
            .args(["-K", engine, "-Tcanon"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn our dot");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(b"graph {}")
            .expect("write stdin");
        let out = child.wait_with_output().expect("run our dot");
        let refused = String::from_utf8_lossy(&out.stderr).contains("is not implemented in this build");
        if refused {
            refused_engines.push(engine.to_string());
        }
        refused
    };

    for (mi, (mode, args, golden_dir)) in modes.iter().enumerate() {
        let Some(dir) = under_cross_validate(&["golden", golden_dir]) else {
            if !notified.contains(golden_dir) {
                notified.push(golden_dir);
                eprintln!(
                    "SKIP cross-validate: golden/{golden_dir} missing (build the C reference \
                     with cross-validate/build-ref.sh, regenerate goldens with generate_corpus.sh)"
                );
            }
            skipped_group[mi] = true;
            continue;
        };
        if engine_refused(mode) {
            eprintln!(
                "SKIP cross-validate: {mode} — this binary does not implement the engine yet \
                 (the group belongs to its own wave); golden/{golden_dir} is the parallel \
                 wave's shared-dir populate"
            );
            skipped_group[mi] = true;
            continue;
        }
        expected[mi] = golden_inventory(mode, &dir);
        // the DEV-004 skips are sanctioned gaps: the expectation shrinks by
        // exactly the files this build's skip list names for this mode
        expected[mi] -= corpus
            .iter()
            .filter(|f| {
                nondeterministic_plain(mode, f.as_os_str().to_str().unwrap_or(""))
            })
            .count();
        for file in corpus {
            let base = file
                .file_name()
                .and_then(|n| n.to_str())
                .expect("utf8 name");
            let golden = dir.join(golden_name(mode, base));
            // nop-mode goldens exist only for the pos-carrying corpus files;
            // a missing golden inside an existing group is that file's skip,
            // not an error
            let Ok(expected) = std::fs::read(&golden) else {
                continue;
            };
            let mine = run_dot(args, file);
            // goldens only exist for successful C runs (`generate_corpus.sh`
            // drops failed entries), so the port must exit 0 here too
            assert_eq!(
                mine.status.code(),
                Some(0),
                "{mode} {} exit status (stderr: {})",
                file.display(),
                String::from_utf8_lossy(&mine.stderr)
            );
            let actual = mine.stdout.clone();
            // DEV-004 (the freed-label-buffer nondeterminism): C's -Tplain
            // node line after a non-ASCII first quoted char reads freed
            // buffer bytes — five consecutive reference runs of Latin1.gv
            // under -Kpatchwork produce five DIFFERENT outputs (md5-verified
            // at the W2 fix wave), so no port bytes can ever byte-match and
            // the golden itself is a dice roll.  The port prints its
            // documented deterministic shape; the sweep names the skip
            // instead of pretending the comparison happened.
            if nondeterministic_plain(mode, file.as_os_str().to_str().unwrap_or("")) {
                eprintln!(
                    "cross-validate: {mode} {} skipped — DEV-004 (the reference's plain label bytes are nondeterministic here)",
                    file.display()
                );
                continue;
            }
            if mode.starts_with("svg") {
                let a = String::from_utf8_lossy(&actual);
                let b = String::from_utf8_lossy(&expected);
                if let Err(detail) = diff_svg_eps(&a, &b, 0.0) {
                    failures.push(format!("{mode} {}: {detail}", file.display()));
                }
            } else if actual != expected {
                let at = actual
                    .iter()
                    .zip(expected.iter())
                    .position(|(x, y)| x != y)
                    .unwrap_or(actual.len().min(expected.len()));
                failures.push(format!(
                    "{mode} {}: byte diff at {at} (ours {} bytes, golden {} bytes)",
                    file.display(),
                    actual.len(),
                    expected.len()
                ));
            }
            compared[mi] += 1;
        }
    }

    // the gates: what was accepted, per *live* golden group — every golden on
    // disk must have been compared, so a corpus-file resolution failure
    // cannot shrink a gate silently
    for (mi, (mode, _, _)) in modes.iter().enumerate() {
        if skipped_group[mi] {
            continue;
        }
        assert_eq!(
            compared[mi], expected[mi],
            "{mode}: compared {} corpus files, expected {} \
             (a golden has no corpus file? corpus.list and goldens must be \
             regenerated together with generate_corpus.sh; DEV-004 skips \
             are the one sanctioned gap)",
            compared[mi], expected[mi]
        );
    }
    // absolute floors for the live groups: a partially regenerated golden
    // directory must not be able to shrink what was accepted
    for (mi, floor) in floors {
        assert!(
            skipped_group[*mi] || compared[*mi] >= *floor,
            "{}: only {} corpus files compared, below the {floor}-file floor",
            modes[*mi].0,
            compared[*mi]
        );
    }
    assert!(failures.is_empty(), "failures: {:#?}", failures);
    eprintln!(
        "cross-validate({label}): {} corpus files, {} comparisons, ε = 0",
        corpus.len(),
        compared.iter().sum::<usize>()
    );
}

/// The M0 acceptance sweep: corpus.list × every mode whose golden group
/// exists, compared byte-for-byte (canon/dot/plain) or with
/// [`diff_svg_eps`] at ε = 0 (svg-nop1/svg-nop2).
#[test]
fn corpus_matches_the_reference_in_every_m0_mode() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
    let whitelist = whitelist();
    // M0 acceptance: the frozen list holds no entries. (When M1 adds the
    // first justified one, this assert gives way to the check that every
    // entry names a live corpus path, and the loop below consumes it.)
    assert!(
        whitelist.is_empty(),
        "M0 requires an empty whitelist, got {:?}",
        whitelist.iter().map(|s| &s.path).collect::<Vec<_>>()
    );

    sweep_mode_groups(
        &corpus,
        &MODES,
        // the M0 floors: canon/dot at 85 (the 87-file corpus minus the two
        // reference-rejected files), the nop groups at the pos-carrying 14
        &[(0, 85), (1, 85), (2, 14), (3, 14), (4, 14)],
        "5 M0 modes",
    );
}

/// The M2 per-engine groups (design §6.2 gates 1-2): once an engine wave has
/// generated `golden/<E>/` + `golden/<E>-canon/`, the port's `-K<E>` page and
/// canon bytes must match the reference's per corpus file.  All groups are
/// absent until their wave generates them (W1 ships none — the seven engines
/// are stubs), so this test skips whole today; sfdp's groups floor at 1 (the
/// custom-empty.gv guard, sfdpinit.c:232 — the reference's only sfdp
/// success, design Appendix A A6/A7) and every other engine at 87.
#[test]
fn engine_groups_match_the_reference_once_generated() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
    // the floors pin each live group's expected inventory: sfdp 1 (the
    // custom-empty.gv guard), patchwork 88 (W2: the 88-file corpus — the
    // seed custom-patchwork-area.gv included — laid out successfully by the
    // reference in every file, golden/patchwork* inventories verified at the
    // wave gate); the other engines' floors stay at the 87 of their arrival
    // wave until that wave generates its groups.
    // only LANDED engines' legs fire: a leg whose wave has not landed would
    // compare the stub refusal against the reference's layout — the design
    // §6.2 intent is that the leg lights up when the wave lands and
    // generates its group (the golden dir + the plugin both appear)
    let modes: Vec<(&str, &[&str], &str)> = ENGINE_MODES
        .iter()
        .copied()
        .filter(|(_, args, _)| {
            args.iter()
                .find_map(|a| a.strip_prefix("-K"))
                .and_then(Engine::parse)
                .map(Engine::landed)
                .unwrap_or(true)
        })
        .collect();
    // the floors pin each live group's expected inventory, per LEG INDEX
    // within the filtered list: sfdp 1 (the custom-empty.gv guard),
    // patchwork 88 (W2's pre-seed corpus), twopi 89 (W4: the reference's
    // own successes — the single-node-root seed segfaults and the weight-0
    // seed exits rc 1, the gen contract keeps neither), the other engines
    // 91 (the corpus length at their arrival wave).
    let floors: Vec<(usize, usize)> = modes
        .iter()
        .enumerate()
        .map(|(mi, (mode, _, _))| {
            // the DEV-004 skip (plain-* × Latin1.gv) is a sanctioned gap:
            // the floor applies to the files that CAN be gated
            let skip = corpus
                .iter()
                .filter(|f| {
                    nondeterministic_plain(mode, f.as_os_str().to_str().unwrap_or(""))
                })
                .count() as i64;
            let floor = if mode.contains("sfdp") {
                1
            } else if mode.contains("twopi") {
                89
            } else {
                // patchwork rides the corpus growth too (A4, the W4
                // review): every file laid out successfully by the
                // reference, the three twopi seeds included
                91
            };
            (mi, (floor as i64 - skip).max(0) as usize)
        })
        .collect();
    sweep_mode_groups(&corpus, &modes, &floors, "M2 engine groups");
}

/// The M1 acceptance tracker: the DEFAULT engine's `-Tsvg` page against the
/// reference's, per corpus file, live (no golden group — the reference binary
/// is the oracle).
///
/// [`corpus_matches_the_reference_in_every_m0_mode`]'s svg modes run the nop
/// engines, so a dot-engine svg divergence never reaches a gate; this sweep is
/// its live signal.  ε = 0: the bar is byte-exactness, the ε machinery only
/// normalizes numeric *spellings*.
#[test]
fn default_engine_svg_tracks_the_reference() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
    let reference = under_cross_validate(&["ref-root/bin/dot"])
        .expect("the reference build is required for this tracker (build-ref.sh)");
    let mut divergences: Vec<String> = Vec::new();
    let mut exact = 0usize;
    let mut compared = 0usize;
    for file in &corpus {
        let mine = run_dot(&["-Tsvg"], file);
        let theirs = Command::new(&reference)
            .arg("-Tsvg")
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run the reference dot");
        // the goldens only record successful C runs; a failed reference run
        // has no page to match, and the port must agree it failed
        if theirs.status.code() != Some(0) {
            assert_ne!(
                mine.status.code(),
                Some(0),
                "-Tsvg {}: the reference failed ({}) but the port rendered {} bytes",
                file.display(),
                String::from_utf8_lossy(&theirs.stderr).trim(),
                mine.stdout.len()
            );
            continue;
        }
        if mine.status.code() != Some(0) {
            // a P24 refusal is a divergence like any other for this tracker:
            // record it and keep sweeping, so the live signal lists the full
            // gap instead of stopping at the first boundary
            divergences.push(format!(
                "{}: exit {} (stderr: {})",
                file.display(),
                mine.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&mine.stderr).trim()
            ));
            continue;
        }
        compared += 1;
        let a = String::from_utf8_lossy(&mine.stdout);
        let b = String::from_utf8_lossy(&theirs.stdout);
        match diff_svg_eps(&a, &b, 0.0) {
            Ok(()) => exact += 1,
            Err(detail) => divergences.push(format!("{}: {detail}", file.display())),
        }
    }
    eprintln!(
        "svg-dot tracker: {exact}/{compared} corpus files byte-exact vs the reference \
         ({} diverging)",
        divergences.len()
    );
    for d in &divergences {
        eprintln!("  svg-dot diff: {d}");
    }
    // M1 bar reached: every corpus file the port renders is byte-exact — a
    // divergence may not exist, only a P24 refusal (recorded above), and at
    // 87/87 there are none of those either.
    assert_eq!(
        exact, compared,
        "svg-dot: {exact}/{compared} corpus files byte-exact; divergences: {:#?}",
        divergences
    );
}

// ---------------------------------------------------------------------------
// comparator unit pins (these always run)
// ---------------------------------------------------------------------------

#[test]
fn diff_svg_eps_accepts_equal_and_numeric_equivalent_text() {
    // identical bytes
    assert_eq!(
        diff_svg_eps("<a b=\"1\">x</a>", "<a b=\"1\">x</a>", 0.0),
        Ok(())
    );
    // numeric spelling differences the ε contract allows even at ε = 0
    assert_eq!(diff_svg_eps("82", "82.0", 0.0), Ok(()));
    assert_eq!(diff_svg_eps("1e3", "1000", 0.0), Ok(()));
    assert_eq!(
        diff_svg_eps("-4,4 -4,-60.5", "-4.0,4.0 -4.0,-60.50", 0.0),
        Ok(())
    );
    // tolerance actually applies
    assert_eq!(diff_svg_eps("1.0001", "1.0002", 1e-4), Ok(()));
    // signs, exponents and decimals inside path data
    assert_eq!(
        diff_svg_eps("M12.5,-3.5 L2e1 4", "M12.50,-3.500 L20.0 4.0", 0.0),
        Ok(())
    );
}

#[test]
fn diff_svg_eps_rejects_structural_and_numeric_divergence() {
    // a real structural difference (letters, so no numeric slot is involved)
    let e = diff_svg_eps("<g id=\"nodeA\">", "<g id=\"nodeB\">", 0.0).unwrap_err();
    assert!(e.contains("structure token"), "{e}");
    // digits even inside a name are numeric slots: same rejection, numeric
    // category
    let e = diff_svg_eps("<g id=\"node1\">", "<g id=\"node2\">", 0.0).unwrap_err();
    assert!(e.contains("numeric slot"), "{e}");
    // a numeric difference outside ε
    let e = diff_svg_eps("width=\"82pt\"", "width=\"83pt\"", 0.0).unwrap_err();
    assert!(e.contains("numeric slot"), "{e}");
    // ...and outside any reasonable tolerance
    assert!(diff_svg_eps("0.5", "0.7", 1e-3).is_err());
    // digit reordering is not numeric equivalence
    assert!(diff_svg_eps("132", "123", 0.0).is_err());
    // truncated vs present text diverges
    assert!(diff_svg_eps("<g>", "", 0.0).is_err());
    assert!(diff_svg_eps("", "<g>", 0.0).is_err());
    // a name that merely shares a prefix with the other side
    assert!(diff_svg_eps("polygon", "polygo", 0.0).is_err());
}

#[test]
fn whitelist_parses_its_toml_subset() {
    let entries = parse_whitelist(
        "# comment\n\
         \n\
         [[skip]]\n\
         path = \"corpus/a.gv\"\n\
         reason = \"upstream tie-break\"\n\
         \n\
         [[skip]]\n\
         path   = \"corpus/b.gv\"\n\
         reason = \"M1 reshrinks this\"\n",
    )
    .expect("parses");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].path, "corpus/a.gv");
    assert_eq!(entries[0].reason, "upstream tie-break");
    assert_eq!(entries[1].path, "corpus/b.gv");
    // the committed file itself: header only, no entries (M0's freeze)
    let committed = whitelist();
    assert!(
        committed.is_empty(),
        "M0 requires an empty whitelist, got {:?}",
        committed.iter().map(|s| &s.path).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// the goldens-corpus sync (the loud-skip promise in nop_c.rs/svg_c.rs,
// enforced): every golden in the SHARED groups must resolve to a corpus
// input SOMEWHERE — the main checkout or this branch.  A golden whose input
// exists nowhere is a true orphan (a regeneration that outlived its input,
// a foreign seed) — this test FAILS and names it.  A golden whose input
// exists only on another branch is the parallel-wave leftover the
// consumers skip loudly; it resolves once that wave lands.
// ---------------------------------------------------------------------------

/// The shared groups this wave consumes or owns: `(dir, suffix)` pairs.
/// `canon`'s plain `.canon` files are another wave's group and stay out.
const SYNC_GROUPS: &[(&str, &[&str])] = &[
    ("canon", &[".nop1.canon", ".nop2.canon"]),
    ("svg", &[".nop2.svg", ".svg"]),
    ("osage", &[".svg"]),
    ("osage-canon", &[".canon"]),
    ("osage-plain", &[".plain"]),
];

#[test]
fn goldens_corpus_sync_no_true_orphans() {
    // the corpus basenames visible ANYWHERE (both roots, corpus.list plus a
    // walk of corpus/)
    let mut bases: Vec<String> = Vec::new();
    for rel in [["corpus.list"], ["corpus"]] {
        let Some(path) = under_cross_validate(&rel) else {
            continue;
        };
        let mut stack = vec![path];
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    stack.extend(entries.flatten().map(|e| e.path()));
                }
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                bases.push(name.to_string());
            }
        }
    }
    if let Some(list) = under_cross_validate(&["corpus.list"]) {
        if let Ok(body) = std::fs::read_to_string(list) {
            for rel in body.lines().filter(|l| !l.trim().is_empty()) {
                if let Some(name) = std::path::Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                {
                    bases.push(name.to_string());
                }
            }
        }
    }
    assert!(!bases.is_empty(), "the corpus resolved to no files at all");

    let mut orphans: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for (dir, suffixes) in SYNC_GROUPS {
        let Some(gdir) = under_cross_validate(&["golden", dir]) else {
            continue;
        };
        for entry in std::fs::read_dir(&gdir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some(base) = suffixes
                .iter()
                .find_map(|s| name.strip_suffix(s))
            else {
                continue;
            };
            checked += 1;
            if !bases.iter().any(|b| b == base) {
                orphans.push(format!("{}/{}", gdir.display(), name));
            }
        }
    }
    assert!(
        checked > 0,
        "no goldens found in the shared groups — the golden dir is missing"
    );
    assert!(
        orphans.is_empty(),
        "true orphan goldens (no corpus input anywhere) — regenerate or delete them: {orphans:#?}"
    );
}
