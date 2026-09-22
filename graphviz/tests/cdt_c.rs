//! Cross-validation of `graphviz::cdt` (`dtstrhash` + `Dict`) against the C
//! libcdt reference (Graphviz 16.1.0).
//!
//! Ground truth comes from `cross-validate/c_harness/cdt_order.c`, which
//! builds a `Dtset` dictionary with a cgraph-style string discipline
//! (`size = -1` => `dtstrhash(key, -1)` + `strcmp`) and prints the
//! `dtfirst`/`dtnext` enumeration order. `Dict::iter()` must reproduce it
//! exactly: cgraph's node/edge processing order follows it.
//!
//! The harness binary is compiled on the fly, preferring an installed
//! reference tree (`cross-validate/ref-root/{include,lib}`) and falling back
//! to the cdt sources of the C checkout at `$GV_C` (default
//! `~/src.svg/graphviz`; cdt only needs an empty `config.h`). When neither is
//! available the comparison tests print a SKIP notice and pass, so the crate
//! still tests in a bare environment (cross-validation is then deferred and
//! re-run once the reference build lands).
//!
//! Note on versioning: `lib/cdt` is byte-identical between the pinned
//! 16.1.0 commit (e41c7107) and the checkout HEAD, so building the harness
//! from the checkout is faithful; `ref-root`, when present, is built from the
//! pinned commit and is preferred.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use graphviz::cdt::{Dict, dtstrhash};

// ---------------------------------------------------------------------------
// harness plumbing
// ---------------------------------------------------------------------------

/// Checkout of the C graphviz sources (`$GV_C`, default `~/src.svg/graphviz`).
fn gv_c() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("GV_C") {
        let p = PathBuf::from(dir);
        return if p.is_dir() { Some(p) } else { None };
    }
    let home = env::var_os("HOME")?;
    let p = Path::new(&home).join("src.svg").join("graphviz");
    if p.is_dir() { Some(p) } else { None }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(1)
        .expect("manifest dir has a parent")
        .to_path_buf()
}

fn harness_source() -> PathBuf {
    workspace_root()
        .join("cross-validate")
        .join("c_harness")
        .join("cdt_order.c")
}

/// Installed reference tree, `cross-validate/ref-root` (built by Task 3).
fn ref_root() -> Option<PathBuf> {
    let root = workspace_root().join("cross-validate").join("ref-root");
    if root.join("include").join("cdt").join("cdt.h").is_file() {
        Some(root)
    } else {
        None
    }
}

fn find_libcdt(root: &Path) -> Option<PathBuf> {
    for dir in ["lib64", "lib"] {
        for name in ["libcdt.a", "libcdt.so"] {
            let p = root.join(dir).join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Visible notice: libtest captures `println!`/`eprintln!` of passing tests,
/// so notices go straight to the real streams.
fn notice(msg: &str) {
    let _ = writeln!(std::io::stdout(), "{msg}");
    let _ = writeln!(std::io::stderr(), "{msg}");
}

fn skip(reason: &str) {
    // one notice per test process is enough; the harness can only be missing
    // for one reason per run
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    notice(&format!(
        "[cdt_c] SKIP: C cdt_order harness unavailable ({reason}); \
         cdt cross-validation deferred until the reference build lands"
    ));
}

fn run_cc(mut cmd: Command, what: &str) -> bool {
    match cmd.status() {
        Ok(st) if st.success() => true,
        Ok(st) => {
            notice(&format!("[cdt_c] {what} failed: {st}"));
            false
        }
        Err(e) => {
            notice(&format!("[cdt_c] {what} could not be launched: {e}"));
            false
        }
    }
}

/// True when `bin` exists and is newer than every input it was built from.
fn up_to_date(bin: &Path, inputs: &[&Path]) -> bool {
    let Ok(built) = fs::metadata(bin).and_then(|m| m.modified()) else {
        return false;
    };
    inputs.iter().all(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|m| m <= built)
    })
}

/// Compile (once per test process) and locate the `cdt_order` harness binary.
fn cdt_harness() -> Option<&'static PathBuf> {
    static HARNESS: OnceLock<Option<PathBuf>> = OnceLock::new();
    match HARNESS.get_or_init(build_harness) {
        Some(bin) => Some(bin),
        None => None, // build_harness() already printed the reason
    }
}

fn build_harness() -> Option<PathBuf> {
    let src = harness_source();
    if !src.is_file() {
        skip(&format!("harness source missing: {}", src.display()));
        return None;
    }

    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cdt_harness");
    fs::create_dir_all(&out_dir).expect("create harness build dir");
    let bin = out_dir.join("cdt_order");
    if up_to_date(&bin, &[src.as_path()]) {
        return Some(bin); // built by an earlier test run, sources unchanged
    }

    // Preferred: compile against the installed reference tree (ref-root).
    let ref_install = ref_root().and_then(|root| find_libcdt(&root).map(|lib| (root, lib)));
    if let Some((root, lib)) = ref_install {
        let mut cmd = Command::new("cc");
        cmd.arg("-O2")
            .arg("-I")
            .arg(root.join("include"))
            .arg(&src)
            .arg(&lib)
            .arg("-o")
            .arg(&bin);
        if run_cc(cmd, "harness build against ref-root") {
            return Some(bin);
        }
        notice("[cdt_c] falling back to compiling the cdt sources directly");
    }

    // Fallback: compile the cdt sources of the C checkout with an empty config.h.
    let Some(gv) = gv_c() else {
        skip("no ref-root install and no C graphviz checkout ($GV_C or ~/src.svg/graphviz)");
        return None;
    };
    let cdt_dir = gv.join("lib").join("cdt");
    if !cdt_dir.join("dthash.c").is_file() {
        skip(&format!("no cdt sources under {}", cdt_dir.display()));
        return None;
    }
    fs::write(out_dir.join("config.h"), b"// empty config.h for cdt\n").expect("write config.h");

    let mut sources: Vec<PathBuf> = fs::read_dir(&cdt_dir)
        .expect("read cdt source dir")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .collect();
    sources.sort();
    assert!(
        sources
            .iter()
            .any(|p| p.file_name().is_some_and(|n| n == "dthash.c")),
        "dthash.c missing from the cdt source set"
    );

    let mut cmd = Command::new("cc");
    cmd.arg("-O2")
        .arg("-I")
        .arg(&out_dir)
        .arg("-I")
        .arg(gv.join("lib"))
        .arg("-I")
        .arg(&cdt_dir)
        .arg(&src);
    for s in &sources {
        cmd.arg(s);
    }
    cmd.arg("-o").arg(&bin);
    if run_cc(cmd, "harness build from cdt sources") {
        Some(bin)
    } else {
        skip("compiling the cdt harness failed");
        None
    }
}

/// Feed `lines` to the C harness, return the keys in cdt enumeration order.
fn cdt_order(lines: &[String]) -> Option<Vec<String>> {
    let bin = cdt_harness()?;
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn cdt_order");
    {
        let stdin = child.stdin.as_mut().expect("piped stdin");
        for line in lines {
            stdin.write_all(line.as_bytes()).expect("write key");
            stdin.write_all(b"\n").expect("write newline");
        }
    }
    let out = child.wait_with_output().expect("reap cdt_order");
    let status = out.status;
    assert!(status.success(), "cdt_order exited with {status}");
    Some(String::from_utf8(out.stdout).expect("harness output is utf-8"))
        .map(|s| s.lines().map(str::to_string).collect())
}

// ---------------------------------------------------------------------------
// key generation
// ---------------------------------------------------------------------------

/// Deterministic LCG (Knuth MMIX constants), seeded from a fixed constant so
/// the synthesized key sets are reproducible.
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    /// A unique key whose length varies over both even and odd sizes.
    fn next_key(&mut self) -> String {
        let s = self.next_u64();
        let extra = ((s >> 40) as usize) % 24; // 0..=23 trailing chars
        let mut key = format!("k{:012x}", s >> 24);
        key.push_str(&"abcdefghijklmnopqrstuvwxyz0123456789"[..extra]);
        key
    }
}

fn lcg_keys(n: usize) -> Vec<String> {
    let mut rng = Lcg(0x2F6E_2B17_C0FF_EE01);
    let mut seen = std::collections::HashSet::new();
    let mut keys = Vec::with_capacity(n);
    while keys.len() < n {
        let key = rng.next_key();
        if seen.insert(key.clone()) {
            keys.push(key);
        }
    }
    keys
}

/// `count` pairs of distinct keys landing in the same hash bucket
/// (`hash & 255`), found with the Rust port of `dtstrhash`. The pairs use
/// *distinct* buckets, so within one chain there is exactly one collided pair
/// (insertion order puts the pair's second key at the chain head).
fn bucket_collision_pairs(count: usize) -> Vec<(String, String)> {
    let mut first_in_bucket: HashMap<u32, String> = HashMap::new();
    let mut used_buckets: HashMap<u32, ()> = HashMap::new();
    let mut pairs = Vec::new();
    for i in 0..500_000u32 {
        if pairs.len() == count {
            break;
        }
        let key = format!("c{i:06}");
        let bucket = dtstrhash(key.as_bytes()) & 255;
        if used_buckets.contains_key(&bucket) && !first_in_bucket.contains_key(&bucket) {
            continue; // bucket already taken by a completed pair
        }
        match first_in_bucket.remove(&bucket) {
            Some(first) => {
                pairs.push((first, key));
                used_buckets.insert(bucket, ());
            }
            None => {
                first_in_bucket.insert(bucket, key);
            }
        }
    }
    assert_eq!(
        pairs.len(),
        count,
        "could not find enough bucket collisions"
    );
    pairs
}

/// Apply `-key` (delete) / `key` (insert) / `?key` (dtsearch probe) commands to
/// a `Dict`, mirroring the harness protocol.
///
/// The `?key` branch is where the move-to-front heuristic lives: C's
/// `dtsearch` reorders the bucket chain, so the lookup the model uses has to
/// be the MTF one. The `probe_with_get` switch exists to demonstrate the
/// divergence the non-MTF (`&self`) lookup would produce.
fn rust_dict_from_ops(ops: &[String], probe_with_get: bool) -> Dict<usize> {
    let mut dict: Dict<usize> = Dict::new();
    for (i, op) in ops.iter().enumerate() {
        match op.strip_prefix('-') {
            Some(key) => {
                dict.remove(key);
            }
            None => match op.strip_prefix('?') {
                Some(key) => {
                    if probe_with_get {
                        let _ = dict.get(key);
                    } else {
                        let _ = dict.get_mtf(key);
                    }
                }
                None => {
                    dict.insert(op, i);
                }
            },
        }
    }
    dict
}

/// Whether the comparison tests can run; prints the skip notice otherwise.
/// (Unit tests further down still run without the harness.)
fn harness_available() -> bool {
    if cdt_harness().is_some() {
        return true;
    }
    skip("harness could not be built this run");
    false
}

fn assert_same_order_as_c(ops: &[String]) {
    if !harness_available() {
        return;
    }
    let dict = rust_dict_from_ops(ops, false);
    let rust: Vec<String> = dict.iter().map(|(k, _)| k.to_string()).collect();
    let c = cdt_order(ops).expect("harness output");
    assert_eq!(
        rust, c,
        "Dict::iter() order diverges from C cdt for ops {ops:?}"
    );
}

// ---------------------------------------------------------------------------
// dtstrhash: pinned against C reference values (dtstrhash(key, -1) from the
// libcdt checkout, printed by a throwaway probe program).
// ---------------------------------------------------------------------------

const C_HASHES: &[(&str, u32)] = &[
    ("", 0),
    ("a", 3929054259),
    ("b", 1489814835),
    ("z", 3077610803),
    ("A", 380337203),
    ("ab", 59602712),
    ("abc", 454254095),
    ("hello world", 857718151),
    ("Hello, World!", 449583439),
    ("cluster_1", 679405306),
    ("node-42", 652837571),
    // multi-byte UTF-8
    ("\u{8282}\u{70b9}", 3176853194),
    (
        "The quick brown fox jumps over the lazy dog and keeps running on",
        1708939071,
    ),
    ("0123456789abcdef", 1000676651),
    ("odd", 246296421),
    ("even", 536582204),
];

#[test]
fn dtstrhash_matches_c_reference_values() {
    for (key, want) in C_HASHES {
        assert_eq!(
            dtstrhash(key.as_bytes()),
            *want,
            "dtstrhash({key:?}) diverges from C dtstrhash"
        );
    }
}

#[test]
fn dtstrhash_empty_string_is_zero() {
    // C: n <= 0 branch, loop never runs, h == 0 => (0 + 0) * DT_PRIME == 0.
    assert_eq!(dtstrhash(b""), 0);
}

// ---------------------------------------------------------------------------
// Dict unit behaviour (no harness needed)
// ---------------------------------------------------------------------------

#[test]
fn dict_insert_get_len_and_replace() {
    let mut d: Dict<u32> = Dict::new();
    assert!(d.is_empty());
    assert_eq!(d.insert("a", 1), None);
    assert_eq!(d.insert("b", 2), None);
    assert_eq!(d.len(), 2);
    assert!(d.contains_key("a"));
    assert_eq!(d.get("a"), Some(&1));
    assert_eq!(d.get("missing"), None);
    // cgraph semantics (Dtset): re-inserting a key keeps the stored entry and
    // its position, returning the previous value.
    assert_eq!(d.insert("a", 10), Some(1));
    assert_eq!(d.get("a"), Some(&10));
    assert_eq!(d.len(), 2);
}

#[test]
fn dict_remove_drops_only_the_named_key() {
    let mut d: Dict<u32> = Dict::new();
    for k in ["n1", "n2", "n3"] {
        d.insert(k, 0);
    }
    assert_eq!(d.remove("n2"), Some(0));
    assert_eq!(d.remove("n2"), None);
    assert_eq!(d.remove("never"), None);
    assert_eq!(d.len(), 2);
    assert!(!d.contains_key("n2"));
    // (the surviving keys' order is pinned against the C harness below)
    let keys: Vec<&str> = d.iter().map(|(k, _)| k).collect();
    assert!(keys.contains(&"n1") && keys.contains(&"n3"));
}

// ---------------------------------------------------------------------------
// enumeration order vs the C harness
// ---------------------------------------------------------------------------

#[test]
fn iter_order_matches_c_harness_fixed_keys() {
    let mut keys: Vec<String> = vec![
        String::new(), // empty key
        "a".into(),    // single characters (all share bucket 51 in C)
        "b".into(),
        "z".into(),
        "A".into(),
        "ab".into(),
        "abc".into(), // odd/even lengths exercise the trailing byte
        "hello world".into(),
        "node-42".into(),
        "cluster_1".into(),
        "\u{8282}\u{70b9}".into(), // UTF-8 key
        "The quick brown fox jumps over the lazy dog and keeps running on and \
         on and on through a rather long winding key of well over one hundred \
         characters to stress the two-bytes-at-a-time hash loop and its tail"
            .into(),
    ];
    // hash-collision pairs located with the Rust port of dtstrhash
    for (x, y) in bucket_collision_pairs(8) {
        keys.push(x);
        keys.push(y);
    }
    // duplicates: cdt's Dtset keeps the first insertion (and its position)
    keys.push("dup".into());
    keys.push("dup".into());

    assert_same_order_as_c(&keys);
}

#[test]
fn iter_order_matches_c_harness_100_lcg_keys() {
    let keys = lcg_keys(100);
    assert_eq!(keys.len(), 100);
    let unique: std::collections::HashSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), 100, "LCG keys must be unique");
    assert_same_order_as_c(&keys);
}

#[test]
fn iter_order_matches_c_harness_after_rehash() {
    // 600 keys push size past HLOAD(256) == 512, forcing cdt's dthtab()
    // rehash (in-place chain split) mid-insertion.
    let keys = lcg_keys(600);
    assert_same_order_as_c(&keys);
}

#[test]
fn iter_order_matches_c_harness_after_repeated_rehashes() {
    // 3000 keys cross three growth steps (256 -> 512 -> 1024 -> 2048), so the
    // chain-order effects of consecutive in-place rehashes are cross-checked.
    let keys = lcg_keys(3000);
    assert_same_order_as_c(&keys);
}

#[test]
fn iter_order_matches_c_harness_with_deletions() {
    let mut ops: Vec<String> = lcg_keys(120);
    // delete a deterministic spread of keys, plus keys that were never there
    for i in (0..ops.len()).step_by(3) {
        ops.push(format!("-{}", ops[i]));
    }
    ops.push("-absent-key".into());
    assert_same_order_as_c(&ops);
}

#[test]
fn iter_order_matches_c_harness_after_removals_and_reinserts() {
    let keys = lcg_keys(80);
    let mut ops = keys.clone();
    for k in &keys[10..40] {
        ops.push(format!("-{k}"));
    }
    for k in &keys[10..40] {
        ops.push(k.clone()); // re-insert: goes to the head of its bucket chain
    }
    assert_same_order_as_c(&ops);
}

#[test]
fn dict_matches_harness_order_for_values_too() {
    if !harness_available() {
        return;
    }
    let keys = lcg_keys(50);
    let dict = rust_dict_from_ops(&keys, false);
    let with_values: Vec<String> = dict.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let order = cdt_order(&keys).expect("harness output");
    // every enumerated key must carry the index of its (first) insertion
    for (entry, key) in with_values.iter().zip(order.iter()) {
        assert!(
            entry.starts_with(&format!("{key}=")),
            "enumeration order diverges: {entry} vs {key}"
        );
    }
}

// ---------------------------------------------------------------------------
// dtsearch move-to-front: interleaved lookups reorder the chains, and the
// enumeration order afterwards follows them (dthash.c:149-154, Dtset method,
// `loop <= 0`). cgraph probes its node dicts this way on every node
// statement, so the model's lookups must go through `Dict::get_mtf`.
// ---------------------------------------------------------------------------

/// Insert the collided keys, then dtsearch-probe a caller-chosen half of them
/// before enumerating.
fn mtf_probe_ops(heads: bool) -> Vec<String> {
    let pairs = bucket_collision_pairs(8);
    let mut ops: Vec<String> = Vec::new();
    for (first, second) in &pairs {
        // insertion order: `second` ends up at the chain head, `first` behind it
        ops.push(first.clone());
        ops.push(second.clone());
    }
    for (first, second) in &pairs {
        let probed = if heads { second } else { first };
        ops.push(format!("?{probed}"));
    }
    ops.push("?absent-key".into()); // a miss must not reorder anything
    ops
}

#[test]
fn iter_order_matches_c_harness_after_dtsearch_probes() {
    // probing the non-head element of every collided chain moves it to the
    // front; the enumeration order must follow
    assert_same_order_as_c(&mtf_probe_ops(false));
}

#[test]
fn iter_order_matches_c_harness_after_head_probes() {
    // probing the chain head is a no-op for cdt (it is already in front), so
    // this pins that get_mtf does not reorder beyond what C does
    assert_same_order_as_c(&mtf_probe_ops(true));
}

#[test]
fn non_mtf_lookup_diverges_from_c_after_probes() {
    // the reason the MTF lookup exists: a `&self` lookup cannot reproduce C
    // here. Documented divergence, asserted positively.
    if !harness_available() {
        return;
    }
    let ops = mtf_probe_ops(false);
    let c = cdt_order(&ops).expect("harness output");
    let dict = rust_dict_from_ops(&ops, true);
    let rust: Vec<String> = dict.iter().map(|(k, _)| k.to_string()).collect();
    assert_ne!(
        rust, c,
        "plain get() unexpectedly reproduced C's post-dtsearch order"
    );
}

#[test]
fn get_mtf_moves_non_head_hit_to_front_of_its_bucket() {
    let pairs = bucket_collision_pairs(1);
    let (first, second) = &pairs[0];
    let mut d: Dict<u32> = Dict::new();
    d.insert(first, 1);
    d.insert(second, 2); // prepended: `second` is the chain head

    // head hit: returns the value, chain untouched
    let before: Vec<String> = d.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(d.get_mtf(second), Some(&mut 2));
    assert_eq!(
        d.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
        before,
        "a head hit must not reorder"
    );

    // non-head hit: value returned, key moved to the front of its bucket
    assert_eq!(d.get_mtf(first), Some(&mut 1));
    let after: Vec<String> = d.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(after[0], *first, "hit must move to its bucket's head");
    assert_eq!(after.len(), before.len());

    // miss: nothing returned, nothing reordered
    assert_eq!(d.get_mtf("absent"), None);
    assert_eq!(
        d.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
        after,
        "a miss must not reorder"
    );
}

#[test]
fn plain_get_does_not_reorder() {
    let pairs = bucket_collision_pairs(1);
    let (first, _) = &pairs[0];
    let mut d: Dict<u32> = Dict::new();
    d.insert(first, 1);
    d.insert("other", 2);
    let before: Vec<String> = d.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(d.get(first), Some(&1));
    assert!(d.contains_key(first));
    assert_eq!(
        d.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
        before
    );
}
