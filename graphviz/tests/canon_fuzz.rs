//! Randomized differential test for the canonical writer: generated DOT
//! graphs must produce byte-identical output to the reference binary's
//! `dot -Tcanon`.
//!
//! The generator (deterministic xorshift, seeded per run) covers the shapes
//! that historically diverged: names needing quotes, HTML-like values,
//! graph/node/edge defaults (including `rank=same` and `cluster=`), anonymous,
//! named and cluster subgraphs, parallel and self edges, and strict graphs.
//! Cases the reference binary rejects (parse errors) are skipped.
//!
//! Skips with a notice when `cross-validate/ref-root/bin/dot` is not
//! installed (see `cross-validate/build-ref.sh`). The companion C harness
//! `cross-validate/c_harness/parse_write.c` pins the underlying pure
//! parse→write layer, which `dot -Tcanon` wraps.

use std::process::{Command, Stdio};

use graphviz::cgraph::parser::parse_dot;
use graphviz::cgraph::write::agwrite;
use graphviz::gvc::{Engine, Job};

/// Resolves a path under `cross-validate/` (repository root; in a worktree
/// the checkout root is three levels up from the crate).
fn under_cross_validate(rel: &[&str]) -> Option<std::path::PathBuf> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [manifest.join(".."), manifest.join("../../../..")] {
        let mut p = root.join("cross-validate");
        for part in rel {
            p.push(part);
        }
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn oracle() -> Option<std::path::PathBuf> {
    let p = under_cross_validate(&["ref-root", "bin", "dot"]);
    if p.is_none() {
        eprintln!(
            "skipping differential fuzz: cross-validate/ref-root/bin/dot not found (see cross-validate/build-ref.sh)"
        );
    }
    p
}

/// Deterministic xorshift64* — same sequence for the same seed, so a failure
/// names a reproducible case.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    /// `n` distinct items of a `&str` pool.
    fn sample_strs<'a>(&mut self, xs: &[&'a str], n: usize) -> Vec<&'a str> {
        let mut pool: Vec<&'a str> = xs.to_vec();
        let mut out = Vec::new();
        for _ in 0..n {
            let i = self.below(pool.len() as u64) as usize;
            out.push(pool.swap_remove(i));
        }
        out
    }
}

const ATTRS: &[(&str, &[&str])] = &[
    ("color", &["red", "blue", "\"\"", "\"light grey\""]),
    ("label", &["\"\\N\"", "\"\"", "\"a b\"", "<<i>x</i>>"]),
    // T8 (A8): the html label classes the parse-error transcription landed —
    // tables (ruled/attr'd), the wrapper productions, entities, and the fatal
    // grammar positions (leading/trailing <HR>, rowless, empty <FONT>,
    // trailing text).  The oracle-rejected shapes exercise the same
    // error-class path the port now transcribes.
    (
        "label",
        &[
            "<<TABLE><TR><TD>x</TD></TR></TABLE>>",
            "<<TABLE BORDER=\"0\" CELLBORDER=\"1\" CELLSPACING=\"0\"><TR><TD>a</TD><TD BGCOLOR=\"lightblue\">b&amp;c</TD></TR><HR/><TR><TD PORT=\"r2\">2</TD></TR></TABLE>>",
            "<<TABLE><TR><TD>a</TD><VR/><TD>b</TD></TR><HR/><TR><TD>c</TD></TR></TABLE>>",
            "<<TABLE><HR><TR><TD>x</TD></TR></TABLE>>",
            "<<TABLE><TR><TD>x</TD></TR><HR></TABLE>>",
            "<<TABLE>x</TABLE>>",
            "<<TABLE></TABLE>>",
            "<<B>b</B> <I>i</I> <U>u</U>>",
            "<<S>s</S>>",
            "<<FONT POINT-SIZE=\"24\" COLOR=\"red\"><TABLE><TR><TD>d</TD></TR></TABLE></FONT>>",
            "<<FONT></FONT>>",
            "<<TABLE><TR><TD>&#65;&amp;&lt;x&gt;</TD></TR></TABLE>>",
            "<<TABLE><TR><TD>&foo;</TD></TR></TABLE>>",
            "<<TABLE><TR><TD>x</TD></TR></TABLE> t>",
            "<<TABLE ROWS=\"*\" COLUMNS=\"*\"><TR><TD>x</TD></TR></TABLE>>",
            "<<TABLE CELLBORDER=\"9\"><TR><TD>x</TD></TR></TABLE>>",
            "<<TABLE><TR><TD><BR ALIGN=\"LEFT\"/>x</TD></TR></TABLE>>",
            "<<TABLE><TR><TD/><TD></TD></TR></TABLE>>",
        ],
    ),
    ("shape", &["box", "ellipse"]),
    ("style", &["bold", "\"\""]),
    ("minlen", &["1", "2"]),
    ("tailport", &["ne", "\"\""]),
    ("headport", &["sw", "\"\""]),
    ("key", &["k1", "\"\""]),
    ("rank", &["same"]),
    ("cluster", &["true", "1", "-1", "0"]),
];
const SUBNAMES: &[Option<&str>] = &[
    Some("cluster_a"),
    Some("cluster_b"),
    Some("\"s 1\""),
    None,
    None,
    Some("cluster_c"),
];

fn rand_attr(rng: &mut Rng) -> String {
    let (name, vals) = rng.pick(ATTRS);
    format!("{}={}", name, rng.pick(vals))
}

fn gen_stmt(rng: &mut Rng, depth: u32, names: &[&str]) -> String {
    let r = rng.below(100);
    if r < 15 && !names.is_empty() {
        let n = rng.below(3) as usize;
        let attrs: Vec<String> = (0..n).map(|_| rand_attr(rng)).collect();
        return format!("{} [{}];", rng.pick(names), attrs.join(", "));
    }
    if r < 25 && !names.is_empty() {
        let n = rng.below(3) as usize;
        let attrs: Vec<String> = (0..n).map(|_| rand_attr(rng)).collect();
        return format!(
            "{} -> {} [{}];",
            rng.pick(names),
            rng.pick(names),
            attrs.join(", ")
        );
    }
    if r < 32 {
        let n = 1 + rng.below(2) as usize;
        let attrs: Vec<String> = (0..n).map(|_| rand_attr(rng)).collect();
        return format!(
            "{} [{}];",
            rng.pick(&["graph", "node", "edge"]),
            attrs.join(", ")
        );
    }
    if r < 40 && !names.is_empty() {
        let n_pick = 1 + rng.below(2) as usize;
        let picked = rng.sample_strs(names, n_pick);
        return format!("{};", picked.join(" "));
    }
    if r < 55 {
        let inner: Vec<String> = (0..(1 + rng.below(3)))
            .map(|_| gen_stmt(rng, depth + 1, names))
            .collect();
        let mut stmts = inner;
        if rng.below(10) < 4 {
            stmts.push("rank=same;".to_string());
        }
        return format!("{{ {} }}", stmts.join(" "));
    }
    if r < 70 && depth < 3 {
        let head = match rng.pick(SUBNAMES) {
            Some(name) => format!("subgraph {} ", name),
            None => String::new(),
        };
        let inner: Vec<String> = (0..(1 + rng.below(4)))
            .map(|_| gen_stmt(rng, depth + 1, names))
            .collect();
        let mut stmts = inner;
        if !names.is_empty() && rng.below(10) < 6 {
            stmts.push(format!("{} -> {};", rng.pick(names), rng.pick(names)));
        }
        if !names.is_empty() && rng.below(10) < 4 {
            stmts.push(format!("{} -> {};", rng.pick(names), rng.pick(names)));
        }
        return format!("{}{{ {} }}", head, stmts.join(" "));
    }
    if !names.is_empty() {
        return format!("{} -> {};", rng.pick(names), rng.pick(names));
    }
    "a;".to_string()
}

fn gen_graph(rng: &mut Rng) -> String {
    let kind = rng.pick(&["digraph", "digraph", "graph"]);
    let strict = if rng.below(10) < 2 { "strict " } else { "" };
    let mut hdr = format!("{}{}", strict, kind);
    if let Some(name) = rng.pick(&[Some("G"), Some("\"g h\""), Some(""), None]) {
        hdr.push(' ');
        hdr.push_str(name);
    }
    hdr.push_str(" {");
    let pool = ["a", "b", "c", "d", "e"];
    let n_names = 2 + rng.below(4) as usize;
    let names = rng.sample_strs(&pool, n_names);
    let mut body: Vec<String> = names
        .iter()
        .filter(|_| rng.below(10) < 5)
        .map(|n| format!("{};", n))
        .collect();
    for _ in 0..(2 + rng.below(7)) {
        body.push(gen_stmt(rng, 0, &names));
    }
    format!("{}\n{}}}", hdr, body.join("\n"))
}

fn run_mine(src: &str) -> Vec<u8> {
    // the W2 wave parameterization (design §6.2 gate 3): FUZZ_ENGINE=<name>
    // re-targets the harness at another engine — the case SEEDS stay fixed
    // (0x5EED600D + i), only the layout engine under the canon write moves.
    // Rides [`Job`] (not the Job-less `gvc::layout`) so the engine's
    // diagnostics sink survives the call.
    let engine = match std::env::var("FUZZ_ENGINE").ok().as_deref() {
        Some(name) => Engine::parse(name).unwrap_or_else(|| panic!("FUZZ_ENGINE: unknown engine {name}")),
        None => Engine::Dot,
    };
    run_mine_with(engine, src)
}

/// The engine-parameterized twin (design 2026-10-03-m2-all-engines-design.md
/// §5 item 7): an engine wave's fuzz runs its own [`Engine`] here and passes
/// `-K<spelling>` to the oracle, comparing `-K<E> -Tcanon` byte-for-byte.
/// W1 ships the seam with only dot wired.
fn run_mine_with(engine: Engine, src: &str) -> Vec<u8> {
    let mut g = parse_dot(src).expect("generated input must parse");
    // `dot -Tcanon` pipelines parse → layout → write: the ranking phase's
    // cluster mutation happens under the engine (dot.c:63-72), so the fuzz
    // side runs it too. Gate-discipline rewire (RULEBOOK section 7, item 5).
    // T2 routed the dispatch through `Job` (the trait seam whose
    // diagnostics sink survives the call) — the fuzz rides the same seam.
    let job = Job {
        engine,
        format: graphviz::gvc::Format::Canon,
        diagnostics: std::cell::RefCell::new(Default::default()),
        y_invert: false,
    };
    job.layout(&mut g).expect("layout should succeed");
    let mut out = Vec::new();
    agwrite(&g, &mut out).expect("write");
    out
}

fn run_oracle(dot: &std::path::Path, src: &str) -> Option<Vec<u8>> {
    let engine = match std::env::var("FUZZ_ENGINE").ok().as_deref() {
        Some(name) => Engine::parse(name).unwrap_or_else(|| panic!("FUZZ_ENGINE: unknown engine {name}")),
        None => Engine::Dot,
    };
    run_oracle_with(engine, dot, src)
}

/// [`run_oracle`] under another engine (`-K<spelling> -Tcanon`).
fn run_oracle_with(engine: Engine, dot: &std::path::Path, src: &str) -> Option<Vec<u8>> {
    let mut child = Command::new(dot)
        .arg(format!("-K{}", engine.name()))
        .arg("-Tcanon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn reference dot");
    use std::io::Write;
    child.stdin.as_mut().unwrap().write_all(src.as_bytes()).ok();
    let out = child.wait_with_output().expect("wait for reference dot");
    if out.status.success() {
        Some(out.stdout)
    } else {
        None // reference rejected the case; nothing to compare
    }
}

#[test]
fn generated_graphs_match_dot_tcanon_byte_for_byte() {
    let Some(dot) = oracle() else { return };
    // 900 (raised from 120 at the T5 gate): the extension reached the
    // abomination boundary — labeled non-adjacent flat edge on rank 0,
    // flat.c:186 — on seeds 0x5EED600D+239/+240/+823/+824, which the
    // corpus alone never hits.  Kept: the generator is a reviewer of
    // record.  Typical split: ~596 accepted by the reference, ~304
    // rejected parse shapes.  FUZZ_CASES raises it for a one-off deep pass
    // (T8 A8: several thousand comparisons across the new html classes).
    let cases = std::env::var("FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(900);
    let case_count: u64 = cases;
    let mut checked = 0u64;
    let mut skipped = 0u64;
    for i in 0..case_count {
        let mut rng = Rng::new(0x5EED_600D + i);
        let src = gen_graph(&mut rng);
        let Some(expected) = run_oracle(&dot, &src) else {
            skipped += 1;
            continue;
        };
        let mine = run_mine(&src);
        if mine != expected {
            let show = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            panic!(
                "case {i} (seed 0x{:08X}+{i}) diverged.\ninput:\n{}\nexpected:\n{}\nactual:\n{}",
                0x5EED_600Du32 as u64,
                src,
                show(&expected),
                show(&mine)
            );
        }
        checked += 1;
    }
    // eprintln: cargo's capture swallows stdout in a passing run, and this
    // line is the run's evidence
    eprintln!(
        "differential fuzz: {checked}/{case_count} cases byte-exact ({} rejected by the reference)",
        skipped
    );
    assert!(checked > 0, "no case survived the reference parser");
}

/// A graph whose objects carry the map attributes the devices read: `URL`,
/// `tooltip`, `target`, labels, the shapes whose geometry differs per device
/// (circle/ellipse/polygon/box/plaintext), clusters and penwidths.
fn gen_map_graph(rng: &mut Rng) -> String {
    let kind = rng.pick(&["digraph", "digraph", "graph"]);
    let mut out = format!("{kind} {{\n");
    if rng.below(10) < 6 {
        out.push_str("  graph [URL=\"http://g/\"];\n");
    }
    if rng.below(10) < 4 {
        out.push_str("  graph [tooltip=\"gt\", target=\"_top\"];\n");
    }
    if rng.below(10) < 5 {
        out.push_str(&format!("  samplepoints={};\n", 4 + rng.below(20)));
    }
    let pool = ["a", "b", "c", "d", "e"];
    let n_names = 2 + rng.below(4) as usize;
    let names = rng.sample_strs(&pool, n_names);
    let shapes = [
        "box", "circle", "ellipse", "doublecircle", "polygon", "plaintext", "none",
        "point", "octagon",
    ];
    for n in &names {
        let mut attrs: Vec<String> = Vec::new();
        if rng.below(10) < 7 {
            attrs.push(format!("URL=\"http://n/{n}\""));
        }
        if rng.below(10) < 4 {
            attrs.push(format!("tooltip=\"tip {n}\""));
        }
        if rng.below(10) < 3 {
            attrs.push("target=\"_blank\"".to_string());
        }
        if rng.below(10) < 6 {
            attrs.push(format!("shape={}", rng.pick(&shapes)));
        }
        if rng.below(10) < 3 {
            attrs.push(format!("peripheries={}", rng.below(3)));
        }
        if rng.below(10) < 3 {
            attrs.push("style=filled".to_string());
        }
        if rng.below(10) < 3 {
            attrs.push(format!("label=\"L{n}\""));
        }
        if attrs.is_empty() {
            out.push_str(&format!("  {n};\n"));
        } else {
            out.push_str(&format!("  {n} [{}];\n", attrs.join(", ")));
        }
    }
    for _ in 0..(2 + rng.below(6)) {
        let a = rng.pick(&names);
        let b = rng.pick(&names);
        let op = if *kind == "digraph" { "->" } else { "--" };
        let mut attrs: Vec<String> = Vec::new();
        if rng.below(10) < 7 {
            attrs.push("URL=\"http://e/\"".to_string());
        }
        if rng.below(10) < 4 {
            attrs.push("tooltip=\"et\"".to_string());
        }
        if rng.below(10) < 3 {
            attrs.push(format!("penwidth={}", 1 + rng.below(4)));
        }
        if rng.below(10) < 3 {
            attrs.push("label=\"el\"".to_string());
        }
        if rng.below(10) < 3 {
            attrs.push(format!("arrowhead={}", rng.pick(&["normal", "vee", "dot", "none"])));
        }
        if attrs.is_empty() {
            out.push_str(&format!("  {a} {op} {b};\n"));
        } else {
            out.push_str(&format!("  {a} {op} {b} [{}];\n", attrs.join(", ")));
        }
    }
    if rng.below(10) < 4 {
        out.push_str("  subgraph cluster_x {\n");
        if rng.below(10) < 6 {
            out.push_str("    URL=\"http://c/\"; tooltip=\"ct\";\n");
        }
        out.push_str(&format!("    {}", rng.pick(&names)));
        out.push_str(";\n  }\n");
    }
    out.push_str("}\n");
    out
}

/// Runs one binary with stdin and returns (stdout, stderr, exit code).
fn run_bin(bin: &std::path::Path, args: &[&str], src: &str) -> (Vec<u8>, Vec<u8>, Option<i32>) {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    use std::io::Write;
    child.stdin.as_mut().unwrap().write_all(src.as_bytes()).ok();
    let out = child.wait_with_output().expect("wait");
    (out.stdout, out.stderr, out.status.code())
}

#[test]
#[ignore = "oracle differential fuzz; run in the wave gate"]
fn generated_graphs_match_the_map_devices_byte_for_byte() {
    let Some(dot) = oracle() else { return };
    let mine = std::path::PathBuf::from(env!("CARGO_BIN_EXE_dot"));
    let mut compared = 0usize;
    for seed in 0..60u64 {
        let src = gen_map_graph(&mut Rng::new(0x5EED_4A9D + seed));
        for f in ["cmap", "cmapx", "cmapx_np", "imap", "imap_np", "ismap"] {
            for e in ["dot", "neato", "fdp", "nop2"] {
                let args = ["-K", e, &format!("-T{f}")];
                let (mo, me, mc) = run_bin(&mine, &args, &src);
                let (ro, re, rc) = run_bin(&dot, &args, &src);
                assert_eq!(
                    (String::from_utf8_lossy(&mo).to_string(), String::from_utf8_lossy(&me).to_string(), mc),
                    (String::from_utf8_lossy(&ro).to_string(), String::from_utf8_lossy(&re).to_string(), rc),
                    "map fuzz divergence: seed {seed} {args:?}\n{src}"
                );
                compared += 1;
            }
        }
    }
    assert!(compared > 0);
}

/// A graph whose objects carry the paint vocabulary the tk/fig/pic/pov
/// devices read: named colours, #rrggbb, HSV triples, gradient fills,
/// transparent, pen widths, the dash/dot/bold/invis styles, font families
/// (including one outside pic's troff table, which drives its error path),
/// and the shapes whose outline differs per device.
fn gen_paint_graph(rng: &mut Rng) -> String {
    let kind = rng.pick(&["digraph", "digraph", "graph"]);
    let mut out = format!("{kind} {{\n");
    if rng.below(10) < 5 {
        out.push_str(&format!(
            "  graph [bgcolor={}];\n",
            rng.pick(&[
                "\"white\"",
                "\"#e0e0ff\"",
                "\"transparent\"",
                "\"0.1 0.2 0.8\"",
            ])
        ));
    }
    if rng.below(10) < 4 {
        out.push_str(&format!(
            "  graph [label={}, fontsize={}];\n",
            rng.pick(&["\"G\"", "\"a b\"", "\"x\\ny\""]),
            8 + rng.below(10)
        ));
    }
    if rng.below(10) < 4 {
        out.push_str(&format!(
            "  node [fontname={}, fontsize={}];\n",
            rng.pick(&["\"Times-Roman\"", "\"Helvetica\"", "\"Courier\""]),
            8 + rng.below(12)
        ));
    }
    let pool = ["a", "b", "c", "d", "e"];
    let n_names = 2 + rng.below(4) as usize;
    let names = rng.sample_strs(&pool, n_names);
    let shapes = [
        "box", "ellipse", "circle", "diamond", "polygon", "point", "plaintext", "record",
        "doublecircle", "none",
    ];
    let fills = [
        "\"red\"", "\"blue\"", "\"#80c0ff\"", "\"0.3 0.6 0.9\"", "\"transparent\"",
        "\"lightgrey\"", "\"yellow\"", "\"green\"", "\"red:blue\"",
    ];
    let pens = [
        "\"black\"", "\"red\"", "\"#204080\"", "\"0.1 0.9 0.4\"", "\"transparent\"",
        "\"lightgrey\"",
    ];
    let styles = [
        "filled", "\"filled,rounded\"", "\"filled,dashed\"", "dashed", "dotted", "bold",
        "invis", "\"setlinewidth(3)\"", "\"filled,radial\"",
    ];
    for n in &names {
        let mut attrs: Vec<String> = vec![format!("shape={}", rng.pick(&shapes))];
        if rng.below(10) < 8 {
            attrs.push(format!("fillcolor={}", rng.pick(&fills)));
        }
        if rng.below(10) < 7 {
            attrs.push(format!("color={}", rng.pick(&pens)));
        }
        if rng.below(10) < 6 {
            attrs.push(format!("style={}", rng.pick(&styles)));
        }
        if rng.below(10) < 4 {
            attrs.push(format!("penwidth={}", 1 + rng.below(4)));
        }
        if rng.below(10) < 3 {
            attrs.push(format!("fontcolor={}", rng.pick(&pens)));
        }
        if rng.below(10) < 3 {
            attrs.push(format!("fontname={}", rng.pick(&["\"Times-Roman\"", "\"NonTroff\""])));
        }
        match rng.below(10) {
            0 => attrs.push("label=\"one\\ntwo\"".to_string()),
            1 => attrs.push("label=\"left\\lright\\l\"".to_string()),
            2 => attrs.push("label=\"\"".to_string()),
            _ => {}
        }
        out.push_str(&format!("  {n} [{}];\n", attrs.join(", ")));
    }
    for _ in 0..(1 + rng.below(4)) {
        let t = rng.pick(&names);
        let h = rng.pick(&names);
        let mut attrs: Vec<String> = Vec::new();
        if rng.below(10) < 7 {
            attrs.push(format!("color={}", rng.pick(&pens)));
        }
        if rng.below(10) < 5 {
            attrs.push(format!("style={}", rng.pick(&styles)));
        }
        if rng.below(10) < 4 {
            attrs.push(format!("penwidth={}", 1 + rng.below(3)));
        }
        if rng.below(10) < 4 {
            attrs.push(format!("arrowhead={}", rng.pick(&["normal", "none", "vee", "dot"])));
        }
        if rng.below(10) < 3 {
            attrs.push(format!("arrowsize={}", 1 + rng.below(3)));
        }
        if rng.below(10) < 3 {
            attrs.push("label=\"e\"".to_string());
        }
        let op = if *kind == "graph" { "--" } else { "->" };
        if attrs.is_empty() {
            out.push_str(&format!("  {t} {op} {h};\n"));
        } else {
            out.push_str(&format!("  {t} {op} {h} [{}];\n", attrs.join(", ")));
        }
    }
    if rng.below(10) < 5 {
        let cname = rng.pick(&["cluster_x", "cluster_y"]);
        let n_members = 1 + rng.below(2) as usize;
        let members: Vec<&str> = rng.sample_strs(&names, n_members);
        out.push_str(&format!(
            "  subgraph {cname} {{ label={}; bgcolor={}; style={}; {} }}\n",
            rng.pick(&["\"c\"", "\"\""]),
            rng.pick(&["\"#ffeedd\"", "\"transparent\"", "\"lightblue\""]),
            rng.pick(&["filled", "dashed", "invis"]),
            members.join("; ")
        ));
    }
    out.push_str("}\n");
    out
}

/// Replaces every 0x-hex run with 0xPTR: tk's -tags carry %p of the drawing
/// object, so the digits are addresses, not layout.
fn mask_pointers(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j] as char).is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xPTR");
                i = j;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

#[test]
#[ignore = "oracle differential fuzz; run in the wave gate"]
fn generated_graphs_match_the_paint_devices_byte_for_byte() {
    let Some(dot) = oracle() else { return };
    let mine = std::path::PathBuf::from(env!("CARGO_BIN_EXE_dot"));
    let mut compared = 0usize;
    for seed in 0..60u64 {
        let src = gen_paint_graph(&mut Rng::new(0x5EED_9A17 + seed));
        for f in ["tk", "fig", "pic", "pov"] {
          for e in ["dot", "neato", "fdp", "nop2"] {
            let args = ["-K", e, &format!("-T{f}")];
            let (mo, me, mc) = run_bin(&mine, &args, &src);
            let (ro, re, rc) = run_bin(&dot, &args, &src);
            let (mo, ro) = (
                mask_pointers(&String::from_utf8_lossy(&mo)),
                mask_pointers(&String::from_utf8_lossy(&ro)),
            );
            let (me, re) = (
                String::from_utf8_lossy(&me).to_string(),
                String::from_utf8_lossy(&re).to_string(),
            );
            assert_eq!(
                (mo, me, mc),
                (ro, re, rc),
                "paint fuzz divergence: seed {seed} {args:?}\n{src}"
            );
            compared += 1;
          }
        }
    }
    eprintln!("paint fuzz: {compared} device comparisons byte-exact");
    assert!(compared > 0);
}

/// svgz is a *device*, not a renderer: the page bytes are exactly the
/// `-Tsvg` page and only the gzip container around them differs.  The
/// deflate *body* is not reproducible (flate2's encoder picks different
/// matches than zlib at memLevel 9), so the comparison is the 10-byte
/// header, the CRC-32 + length trailer and the decompressed payload —
/// the same three parts `sweep_formats.sh` checks under REF_EQUIV.
#[cfg(feature = "svgz")]
#[test]
#[ignore = "oracle differential fuzz; run in the wave gate"]
fn generated_graphs_match_the_svgz_device() {
    let Some(dot) = oracle() else { return };
    let mine = std::path::PathBuf::from(env!("CARGO_BIN_EXE_dot"));
    let mut compared = 0usize;
    for seed in 0..60u64 {
        let src = gen_paint_graph(&mut Rng::new(0x5EED_5C17 + seed));
        for e in ["dot", "neato", "fdp", "nop2"] {
            let args = ["-K", e, "-Tsvgz"];
            let (mo, me, mc) = run_bin(&mine, &args, &src);
            let (ro, re, rc) = run_bin(&dot, &args, &src);
            assert_eq!(mc, rc, "svgz rc: seed {seed} {args:?}\n{src}");
            assert_eq!(
                String::from_utf8_lossy(&me),
                String::from_utf8_lossy(&re),
                "svgz stderr: seed {seed} {args:?}\n{src}"
            );
            assert_eq!(&mo[..10], &ro[..10], "svgz header: seed {seed} {e}");
            if rc != Some(0) {
                continue;
            }
            assert_eq!(
                &mo[mo.len() - 8..],
                &ro[ro.len() - 8..],
                "svgz trailer: seed {seed} {e}"
            );
            let (mp, rp) = (deflate_payload(&mo), deflate_payload(&ro));
            assert_eq!(
                String::from_utf8_lossy(&mp),
                String::from_utf8_lossy(&rp),
                "svgz payload: seed {seed} {e}\n{src}"
            );
            compared += 1;
        }
    }
    eprintln!("svgz fuzz: {compared} container comparisons");
    assert!(compared > 0);
}

#[cfg(feature = "svgz")]
fn deflate_payload(b: &[u8]) -> Vec<u8> {
    use std::io::Read as _;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(b)
        .read_to_end(&mut out)
        .expect("decompress");
    out
}
