//! The M0 acceptance runner: every `cross-validate/corpus.list` file, every
#![allow(
    clippy::possible_missing_else,
    reason = "compacted layout joins block ends and follow-up statements on one line"
)]
use graphviz::gvc::Engine;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArtifactState {
    Present,
    Missing,
}
fn classify_artifact(path: Option<&Path>) -> ArtifactState {
    match path {
        Some(path) if path.exists() => ArtifactState::Present,
        _ => ArtifactState::Missing,
    }
}
fn present_artifact(rel: &[&str]) -> Option<PathBuf> {
    let path = under_cross_validate(rel);
    match classify_artifact(path.as_deref()) {
        ArtifactState::Present => path,
        ArtifactState::Missing => None,
    }
}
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
        return None;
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
fn context(s: &str, at: usize) -> String {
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
struct Skip {
    path: String,
    #[allow(dead_code)]
    reason: String,
}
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
const MODES: &[(&str, &[&str], &str)] = &[
    ("canon", &["-Tcanon"], "canon"),
    ("dot", &["-Tdot"], "dot"),
    ("svg-nop1", &["-Knop1", "-Tsvg"], "svg"),
    ("svg-nop2", &["-Knop2", "-Tsvg"], "svg"),
    ("plain", &["-Knop1", "-Tplain"], "plain"),
];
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
    (
        "canon-patchwork",
        &["-Kpatchwork", "-Tcanon"],
        "patchwork-canon",
    ),
    (
        "plain-patchwork",
        &["-Kpatchwork", "-Tplain"],
        "patchwork-plain",
    ),
    ("svg-osage", &["-Kosage", "-Tsvg"], "osage"),
    ("canon-osage", &["-Kosage", "-Tcanon"], "osage-canon"),
    ("plain-osage", &["-Kosage", "-Tplain"], "osage-plain"),
];
fn golden_name(mode: &str, base: &str) -> String {
    match mode {
        "canon" => format!("{base}.canon"),
        "dot" => format!("{base}.dot.out"),
        "svg-nop1" => format!("{base}.svg"),
        "svg-nop2" => format!("{base}.nop2.svg"),
        "plain" => format!("{base}.plain"),
        m if m.starts_with("canon-") => format!("{base}.canon"),
        m if m.starts_with("svg-") => format!("{base}.svg"),
        m if m.starts_with("plain-") => format!("{base}.plain"),
        other => unreachable!("unknown mode {other}"),
    }
}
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
    .chain(
        std::fs::read_dir(
            dir.parent()
                .expect("golden/ under cross-validate")
                .parent()
                .expect("cross-validate")
                .join("corpus")
                .join("custom"),
        )
        .into_iter()
        .flatten(),
    )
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
                m if m.starts_with("canon-") => name.ends_with(".canon"),
                m if m.starts_with("svg-") => name.ends_with(".svg"),
                m if m.starts_with("plain-") => name.ends_with(".plain"),
                other => unreachable!("unknown mode {other}"),
            }
        })
        .count()
}
const NONDETERMINISTIC_PLAIN: &[(&str, &str)] = &[
    ("plain-patchwork", "Latin1.gv"),
    ("plain-osage", "Latin1.gv"),
    ("plain-twopi", "Latin1.gv"),
    ("plain-neato", "Latin1.gv"),
    ("plain-circo", "Latin1.gv"),
    ("plain-twopi", "oldarrows.gv"),
    ("svg-twopi", "oldarrows.gv"),
];
fn nondeterministic_plain(mode: &str, path: &str) -> bool {
    NONDETERMINISTIC_PLAIN
        .iter()
        .any(|(m, base)| *m == mode && path.ends_with(base))
}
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
    let mut notified: Vec<&str> = Vec::new();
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
        let refused =
            String::from_utf8_lossy(&out.stderr).contains("is not implemented in this build");
        if refused {
            refused_engines.push(engine.to_string());
        }
        refused
    };
    for (mi, (mode, args, golden_dir)) in modes.iter().enumerate() {
        let Some(dir) = present_artifact(&["golden", golden_dir]) else {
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
        expected[mi] -= corpus
            .iter()
            .filter(|f| nondeterministic_plain(mode, f.as_os_str().to_str().unwrap_or("")))
            .count();
        for file in corpus {
            let base = file
                .file_name()
                .and_then(|n| n.to_str())
                .expect("utf8 name");
            let golden = dir.join(golden_name(mode, base));
            let Ok(expected) = std::fs::read(&golden) else {
                continue;
            };
            let mine = run_dot(args, file);
            assert_eq!(
                mine.status.code(),
                Some(0),
                "{mode} {} exit status (stderr: {})",
                file.display(),
                String::from_utf8_lossy(&mine.stderr)
            );
            let actual = mine.stdout.clone();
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
#[test]
fn corpus_matches_the_reference_in_every_m0_mode() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
    let whitelist = whitelist();
    assert!(
        whitelist.is_empty(),
        "M0 requires an empty whitelist, got {:?}",
        whitelist.iter().map(|s| &s.path).collect::<Vec<_>>()
    );
    sweep_mode_groups(
        &corpus,
        &MODES,
        &[(0, 85), (1, 85), (2, 14), (3, 14), (4, 14)],
        "5 M0 modes",
    );
}
#[test]
fn engine_groups_match_the_reference_once_generated() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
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
    let floors: Vec<(usize, usize)> = modes
        .iter()
        .enumerate()
        .map(|(mi, (mode, _, _))| {
            let skip = corpus
                .iter()
                .filter(|f| nondeterministic_plain(mode, f.as_os_str().to_str().unwrap_or("")))
                .count() as i64;
            let floor = if mode.contains("sfdp") {
                1
            } else if mode.contains("twopi") {
                89
            } else {
                91
            };
            (mi, (floor as i64 - skip).max(0) as usize)
        })
        .collect();
    sweep_mode_groups(&corpus, &modes, &floors, "M2 engine groups");
}
#[test]
fn default_engine_svg_tracks_the_reference() {
    let corpus = corpus_files().expect("corpus.list with resolvable files");
    let Some(reference) = present_artifact(&["ref-root/bin/dot"]) else {
        eprintln!(
            "SKIP cross-validate: ref-root/bin/dot missing — default-engine SVG tracker \
             skipped (build the C reference with cross-validate/build-ref.sh)"
        );
        return;
    };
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
    assert_eq!(
        exact, compared,
        "svg-dot: {exact}/{compared} corpus files byte-exact; divergences: {:#?}",
        divergences
    );
}
#[test]
fn diff_svg_eps_accepts_equal_and_numeric_equivalent_text() {
    assert_eq!(
        diff_svg_eps("<a b=\"1\">x</a>", "<a b=\"1\">x</a>", 0.0),
        Ok(())
    );
    assert_eq!(diff_svg_eps("82", "82.0", 0.0), Ok(()));
    assert_eq!(diff_svg_eps("1e3", "1000", 0.0), Ok(()));
    assert_eq!(
        diff_svg_eps("-4,4 -4,-60.5", "-4.0,4.0 -4.0,-60.50", 0.0),
        Ok(())
    );
    assert_eq!(diff_svg_eps("1.0001", "1.0002", 1e-4), Ok(()));
    assert_eq!(
        diff_svg_eps("M12.5,-3.5 L2e1 4", "M12.50,-3.500 L20.0 4.0", 0.0),
        Ok(())
    );
}
#[test]
fn diff_svg_eps_rejects_structural_and_numeric_divergence() {
    let e = diff_svg_eps("<g id=\"nodeA\">", "<g id=\"nodeB\">", 0.0).unwrap_err();
    assert!(e.contains("structure token"), "{e}");
    let e = diff_svg_eps("<g id=\"node1\">", "<g id=\"node2\">", 0.0).unwrap_err();
    assert!(e.contains("numeric slot"), "{e}");
    let e = diff_svg_eps("width=\"82pt\"", "width=\"83pt\"", 0.0).unwrap_err();
    assert!(e.contains("numeric slot"), "{e}");
    assert!(diff_svg_eps("0.5", "0.7", 1e-3).is_err());
    assert!(diff_svg_eps("132", "123", 0.0).is_err());
    assert!(diff_svg_eps("<g>", "", 0.0).is_err());
    assert!(diff_svg_eps("", "<g>", 0.0).is_err());
    assert!(diff_svg_eps("polygon", "polygo", 0.0).is_err());
}
#[test]
fn classify_artifact_distinguishes_missing_from_present() {
    let present = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(classify_artifact(Some(present)), ArtifactState::Present);
    assert_eq!(classify_artifact(None), ArtifactState::Missing);
    let missing = std::env::temp_dir().join(format!(
        "graphviz-rs-missing-artifact-{}",
        std::process::id()
    ));
    assert_eq!(classify_artifact(Some(&missing)), ArtifactState::Missing);
}
#[test]
fn present_artifact_gates_on_existing_artifacts() {
    assert!(present_artifact(&["corpus.list"]).is_some());
    assert!(present_artifact(&["golden", "definitely-not-here"]).is_none());
    assert!(present_artifact(&["ref-root", "bin", "dot-does-not-exist"]).is_none());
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
    let committed = whitelist();
    assert!(
        committed.is_empty(),
        "M0 requires an empty whitelist, got {:?}",
        committed.iter().map(|s| &s.path).collect::<Vec<_>>()
    );
}
const SYNC_GROUPS: &[(&str, &[&str])] = &[
    ("canon", &[".nop1.canon", ".nop2.canon"]),
    ("svg", &[".nop2.svg", ".svg"]),
    ("osage", &[".svg"]),
    ("osage-canon", &[".canon"]),
    ("osage-plain", &[".plain"]),
];
#[test]
fn goldens_corpus_sync_no_true_orphans() {
    if present_artifact(&["golden"]).is_none() {
        eprintln!(
            "SKIP cross-validate: golden/ missing — golden/corpus sync check skipped \
             (build the C reference with cross-validate/build-ref.sh, regenerate \
             goldens with cross-validate/generate_corpus.sh)"
        );
        return;
    }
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
        let Some(gdir) = present_artifact(&["golden", dir]) else {
            continue;
        };
        for entry in std::fs::read_dir(&gdir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some(base) = suffixes.iter().find_map(|s| name.strip_suffix(s)) else {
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
