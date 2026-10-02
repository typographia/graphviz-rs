//! The TA fix-wave oracle pins (docs/specs/2026-10-02-ta-weed-a.md): the
//! probe inputs of every ruled fix, byte-compared against the reference
//! build at test time — no committed goldens (the suites' live-oracle form).
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent** — a skip that can pass silently is a fake gate.  Run with the
//! deep sweep: `cargo test -- --ignored`.
//!
//! Each case pins stdout bytes, stderr bytes and the exit code (the A2/A6
//! class is invisible to stdout alone).  The one deliberate exception is
//! A6's `m9` shape, where the *reference* has no byte surface at all (it
//! segfaults — C UB): there the pin asserts the port's own defined
//! behavior, per the weed-A ruling and RULEBOOK §7.5.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root (three levels up from the crate; worktrees symlink it).
fn under_cross_validate(rel: &[&str]) -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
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

/// The reference `dot`.  Panics when absent (RULEBOOK §7.6).
fn oracle() -> PathBuf {
    under_cross_validate(&["ref-root", "bin", "dot"]).expect(
        "the reference dot is required for the TA fix-wave pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}

struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
    /// True when the process was killed by a signal (no exit code).
    signaled: bool,
}

fn run(bin: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait dot");
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
        signaled: out.status.code().is_none(),
    }
}

/// The pin: our bytes/rc equal the oracle's for `src` under `format`.
fn pin_fmt(format: &str, src: &str) {
    let label = format!("{format} {src:?}");
    let expected = run(&oracle(), &[format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &[format], src);
    assert_eq!(
        got.code, expected.code,
        "exit code diverges from the oracle for {label} \
         (stderr: {} vs {})",
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout bytes diverge from the oracle for {label}"
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
        "stderr bytes diverge from the oracle for {label}"
    );
}

fn pin(src: &str) {
    pin_fmt("-Tplain", src);
}

// ---------------------------------------------------------------------------
// A1 — `concentrate` (input.c:700-701) reaches the Concentrate family
// ---------------------------------------------------------------------------

/// `concentrate=true` merges parallel edges into ONE shared spline
/// (`dot_concentrate`, conc.c) — the weed-A ruling's A1 pin set.  Before the
/// fix the port never wrote `Concentrate`, so every one of these took C's
/// non-concentrate path (conc1 rendered two independent splines where the
/// reference renders one straight shared spline plus its empty partner).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_merges_parallel_edges() {
    pin("digraph{ concentrate=true; a->b; a->b }");
}

/// Concentrate shapes that agree even without the wiring — regression
/// guards: the merged path must keep matching on them.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_chain_and_flat_shapes() {
    pin("digraph{ concentrate=true; a->b; b->c; a->c }");
    pin("digraph{ concentrate=true; a->b [label=\"L\"]; a->b }");
    pin("digraph{ concentrate=true; {rank=same; b; c}; a->b; a->c; b->d; c->d }");
}

/// `dot_concentrate` moves node positions too (position.c:132-137): node `a`
/// sits at x 0.83333 in the reference (0.66667 before the fix).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_shifts_positions() {
    pin(
        "digraph {\n  concentrate=true\n  a -> b; a -> b; a -> b [label=\"L\"]\n  b -> c; c -> a\n  {rank=same; b; c}\n}\n",
    );
}

// ---------------------------------------------------------------------------
// A2 — `splines=""` returns before `State = GVSPLINES` (dotsplines.c:239-240,
// :477), so postproc's `lost %s %s edge` (postproc.c:104) is unreachable
// ---------------------------------------------------------------------------

/// `splines=""` (EDGETYPE_NONE) renders rc 0 with the edges carrying no
/// splines — no `Error: lost a b edge`, no exit 1.  Before the fix the
/// port's translate_drawing ran the edge map unconditionally (no State
/// gate), so every unrouted edge raised `lost … edge` per edge.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_renders_without_lost_edge() {
    pin_fmt("-Tsvg", "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }");
    pin_fmt("-Tplain", "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }");
    pin_fmt("-Tcanon", "graph{ splines=\"\"; a--b; b--c }");
}

// ---------------------------------------------------------------------------
// A3 — `%`-spelled names print C's internal-map ids: one shared odd counter
// (id.c:53-55, `counter*2+1`, fed by EVERY anonymous object creation) routed
// through the per-kind internal map (id.c:104-131, imap.c), cleared at end of
// parse so `agnameof` falls back to `%<id>` (id.c:155-167)
// ---------------------------------------------------------------------------

/// The weed-A probe set, `-Tcanon` byte-vs-ref: `"%1"` prints `"%3"` (the
/// unnamed root draws id 1 first), `"%1" -> "%2"` prints `"%3" -> "%5"`,
/// equal spellings merge, a literal `%` edge key stays unnamed, `%`-spelled
/// subgraph and graph names never print but still draw.  The base port's
/// sequential counter spelled every one of these differently.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn percent_spelled_names_print_internal_map_ids() {
    pin_fmt("-Tcanon", "digraph{ \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" -> \"%2\"; \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" \"%2\" \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ a->b[key=\"%7\"] a->b[key=\"%7\"] }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" -> \"%\" }");
    pin_fmt("-Tcanon", "graph \"%g1\" { a }");
    pin_fmt("-Tcanon", "digraph{ subgraph \"%s1\" { a } subgraph \"%s1\" { b } }");
}

/// The id is observable beyond canon: the SVG `<title>` of an edge is
/// `strdup_and_subst_obj("\\E")`, whose prelude holds the three names in
/// pointers over agnameof's ONE static fallback buffer — so a `%`-spelled
/// tail slot reads the head's id (`%5->%5`, not `%3->%5`), while emit.c's
/// own `agxbput` comment copies before the next call and spells `%3->%5`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn percent_names_and_the_shared_fallback_buffer() {
    // the comment/title split of an edge between two %-spelled nodes
    pin_fmt("-Tsvg", "digraph{ \"%1\" -> \"%2\" }");
    // \E / \T / \H / \G in labels: every fallback slot reads the last
    // fallback name computed
    pin_fmt("-Tplain", "digraph{ \"%1\" -> \"%2\" [label=\"\\E\"] }");
    pin_fmt(
        "-Tplain",
        "digraph \"%g\" { \"%1\" -> \"%2\" [label=\"\\G|\\T|\\H\"] }",
    );
    pin_fmt("-Tplain", "digraph{ \"%1\" -> \"%2\" [xlabel=\"\\T\"] }");
    pin_fmt("-Tsvg", "digraph{ \"%1\" [xlabel=\"\\G\\N\"] \"%2\"; }");
    // stable names are not aliased
    pin_fmt("-Tsvg", "digraph { a -> \"%1\" [xlabel=\"\\T|\\G\"] }");
    pin_fmt("-Tsvg", "digraph \"%x\" { a [xlabel=\"\\G\"] }");
}

// ---------------------------------------------------------------------------
// A4 — flat-edge label vnode geometry: the flat_rev / flat_node label-record
// alias (mincross.c:1055 `ED_label(rev) = ED_label(e)`, flat.c:170
// `ND_label(vn) = ED_label(e)`) routes every later position write to the
// real edge's record
// ---------------------------------------------------------------------------

/// The rank-0 abomination shape: the labeled non-adjacent flat edge's vnode
/// row (−1) participates in the second set_ycoords, and the label record the
/// routing writes is the REAL edge's through the pointer alias.  The base
/// port cloned the record, so the vnode position never reached the edge:
/// graph height 1.2333in instead of 1.1167in and the label at the stale
/// row coordinates.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_edge_label_vnode_geometry() {
    pin("strict digraph {\n  d -> b [label=\"tail\",constraint=false];\n  e -> d;\n  {rank=max; b; d; e}\n}\n");
    pin("strict digraph {\n  d -> b [label=\"tail\",constraint=false,color=green];\n  e -> d [color=blue,style=bold];\n  {rank=max; b; d; e}\n}\n");
}

/// The label POSITION at a normal rank (the second weed-A repro): the
/// reversal virtual carries the label through `flat_rev`, and
/// makeSimpleFlatLabels writes `ED_label(rev)` — the shared record.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_edge_label_position_normal_rank() {
    pin_fmt(
        "-Tplain",
        "graph {\n  nodesep=0.37\n  ranksep=1.10\n  a [label=\"a\\nb\"];\n  d -- c;\n  b -- a [label=\"x\"];\n  a -- b;\n  b -- c [label=\"x\",constraint=false];\n  b -- b [color=green];\n  a -- b [label=\"tail\"];\n  a -- c [label=\"x\",headlabel=\"h\"];\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "graph {\n  nodesep=0.37\n  ranksep=1.10\n  a [label=\"a\\nb\"];\n  d -- c;\n  b -- a [label=\"x\"];\n  a -- b;\n  b -- c [label=\"x\",constraint=false];\n  b -- b [color=green];\n  a -- b [label=\"tail\"];\n  a -- c [label=\"x\",headlabel=\"h\"];\n}\n",
    );
}

// ---------------------------------------------------------------------------
// A6 — the reachable C-UB vspace read (dotsplines.c:1559-1562): r == 1 with
// a root EDGE_LABEL reads GD_rank(g)[-1].v[0], one slot below the rank
// array.  C segfaults deterministically there (no byte oracle exists), so
// this pin asserts the PORT'S OWN defined failure (RULEBOOK §7.5: a killed
// failure becomes a failing test), not reference bytes.
// ---------------------------------------------------------------------------

/// The weed-A m9 shape.  The reference build segfaults on it (rc 139, zero
/// stdout, empty stderr — asserted here as the documented absence of a byte
/// oracle); the port's deliberate abort names the C anchor, exits 101 with
/// zero stdout — the same crash class, never a silently invented value.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn vspace_rank_underflow_is_a_loud_defined_abort() {
    const SRC: &str = "digraph {\n  e -> b [constraint=false,style=dashed,headlabel=\"h\"];\n  e -> d [constraint=false];\n  a -> g [label=\"x\",constraint=false];\n  {rank=source; f; c; a}\n}\n";
    // C has no output surface at this input: the deterministic segfault is
    // the fact the port's deviation is defined against.
    let r = run(&oracle(), &["-Tplain"], SRC);
    assert!(
        r.signaled && r.stdout.is_empty() && r.stderr.is_empty(),
        "the reference is expected to segfault silently on the m9 shape \
         (signaled={}, stdout={} bytes, stderr={:?})",
        r.signaled,
        r.stdout.len(),
        String::from_utf8_lossy(&r.stderr),
    );
    // the port's own defined behavior: the loud abort naming the C UB anchor
    let p = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Tplain"], SRC);
    assert_eq!(
        p.code,
        Some(101),
        "the port must abort at the named site (stderr: {:?})",
        String::from_utf8_lossy(&p.stderr),
    );
    assert!(p.stdout.is_empty(), "an abort writes no stdout");
    let err = String::from_utf8_lossy(&p.stderr);
    assert!(
        err.contains("dotsplines.c:1559-1562"),
        "the abort must name the C UB anchor (stderr: {err:?})"
    );
}

/// The flat.c:110/:154 family (ledger item 29) — the weed-A fuzz seeds that
/// reach `flat_limits` with a rank-0 flat edge whose abomination never
/// fired: `GD_rank(g)[-1].v` is one slot below the array allocate_ranks
/// built, C segfaults there (rc 139, zero stdout, empty stderr — no byte
/// oracle), and the port's deliberate abort names the C site.  The ledger's
/// "default row lays out fine" description never held for these inputs: the
/// port's RankVec index underflow was an accidental panic until this became
/// the intentional abort (the controller's crash-for-crash ruling, the A6
/// shape).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_limits_rank_underflow_is_a_loud_defined_abort() {
    const SEEDS: [&str; 2] = [
        // weed-A fail-1038
        "strict digraph {\n  rankdir=BT\n  b [label=\"L\"];\n  d -> c;\n  b -> b [color=red];\n  c -> b [headlabel=\"h\"];\n  d -> c [label=\"x\",constraint=false,color=red];\n  c -> e [color=red,style=dotted];\n  e -> e;\n  c -> d [constraint=false,style=dashed];\n  d -> c;\n  b -> b;\n  {rank=same; c; e}\n}\n",
        // weed-A fail-5092
        "digraph {\n  rankdir=TB\n  ranksep=0.72\n  c -> b;\n  b -> b;\n  c -> a [label=\"tail\",headlabel=\"h\"];\n  b -> b [style=dashed,taillabel=\"t\"];\n  b -> c [label=\"x\"];\n  a -> c [style=bold];\n  {rank=min; a; b; c}\n}\n",
    ];
    for src in SEEDS {
        // C has no output surface at this input: the deterministic segfault
        // is the fact the port's deviation is defined against.
        let r = run(&oracle(), &["-Tplain"], src);
        assert!(
            r.signaled && r.stdout.is_empty() && r.stderr.is_empty(),
            "the reference is expected to segfault silently on the flat_limits shape \
             (signaled={}, stdout={} bytes, stderr={:?})",
            r.signaled,
            r.stdout.len(),
            String::from_utf8_lossy(&r.stderr),
        );
        // the port's own defined behavior: the loud abort naming the C UB site
        let p = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Tplain"], src);
        assert_eq!(
            p.code,
            Some(101),
            "the port must abort at the named site (stderr: {:?})",
            String::from_utf8_lossy(&p.stderr),
        );
        assert!(p.stdout.is_empty(), "an abort writes no stdout");
        let err = String::from_utf8_lossy(&p.stderr);
        assert!(
            err.contains("flat.c:110"),
            "the abort must name the C UB anchor (stderr: {err:?})"
        );
    }
}

// ---------------------------------------------------------------------------
// portlabel cluster — the exterior head/tail labels under flip and the
// label-record draw gate
// ---------------------------------------------------------------------------

/// `addNodeObj` swaps ND_width/ND_height itself under Flip (postproc.c:351-
/// 361); reading the post-`translate_drawing` row there double-swaps the
/// node obstacle boxes, so the exterior solver chose a box one height off
/// (the weed report's fail-5015 x 57.19 vs 50.19, fail-1047, fail-1131,
/// fail-1014, all rankdir=LR/RL).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn portlabel_exterior_placement_under_flip() {
    pin_fmt("-Tsvg", "graph {\n  rankdir=LR\n  nodesep=1.14\n  ranksep=1.05\n  a [style=dashed];\n  c [shape=plaintext,label=\"long label\",style=dashed];\n  d [shape=plaintext,label=\"\"];\n  c -- c [label=\"mid\"];\n  c -- c [label=\"tail\"];\n  a -- d [color=red,headlabel=\"h\"];\n  b -- a;\n  {rank=min; d; b; f}\n}\n");
    pin_fmt("-Tsvg", "digraph {\n  rankdir=RL\n  nodesep=0.21\n  d -> a [color=blue];\n  a -> d;\n  e -> b [label=\"mid\"];\n  c -> e [style=dashed];\n  c -> e;\n  d -> a [taillabel=\"t\"];\n  b -> c [constraint=false,headlabel=\"h\"];\n}\n");
    pin_fmt("-Tsvg", "digraph {\n  rankdir=RL\n  a [shape=box,style=bold];\n  b -> c [label=\"mid\"];\n  a -> c [constraint=false,taillabel=\"t\"];\n  {rank=max; c}\n}\n");
    // the plain -Tdot attributes ride the same rows
    pin_fmt("-Tdot", "digraph {\n  rankdir=RL\n  a [shape=box,style=bold];\n  b -> c [label=\"mid\"];\n  a -> c [constraint=false,taillabel=\"t\"];\n  {rank=max; c}\n}\n");
    pin_fmt("-Tsvg", "digraph {\n  rankdir=RL\n  a -> b;\n  b -> c;\n  c -> a;\n  d -> e;\n  e -> e [label=\"x\"];\n  b -> b;\n  a -> a [label=\"mid\",constraint=false];\n  {rank=sink; a; b; d}\n  subgraph cluster_8 { c }\n}\n");
}

/// `-Tdot` prints `lp`/`head_lp`/`tail_lp` of any existing record
/// (output.c:377-396, no set gate) while the SVG's `emit_edge_label` draws
/// only a `set` record (emit.c:2889).  A record can exist unplaced — a
/// regular-edge label whose vnode the cluster expansion consumed — and the
/// port then drew a text at the stale (0,0).  The set bit rides its own row.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn unplaced_edge_label_prints_but_does_not_draw() {
    pin_fmt("-Tsvg", "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }");
    pin_fmt("-Tdot", "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }");
    pin_fmt("-Tplain", "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }");
}

// ---------------------------------------------------------------------------
// A5 companion — the emit walk is the CLUSTER tree, not the model-path
// prefix tree: a cluster nested inside a NON-cluster subgraph registers in
// the root's GD_clust (collapse_sets recurses with rg unchanged, rank.c:
// 351-366) and emit_clusters emits it at that level (emit.c:3940-3943)
// ---------------------------------------------------------------------------

/// The weed-A-adjacent repro: cluster_c1 sits inside the non-cluster `clus`
/// and must be emitted among the root's clusters (ref renders three clust
/// groups; the base port rendered two, dropping cluster_c1's group
/// entirely).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_under_noncluster_subgraph_is_emitted() {
    pin_fmt(
        "-Tsvg",
        "graph {\n  subgraph clus {\n    subgraph inner1 { a }\n    subgraph cluster_c1 { b; subgraph deep { c } }\n  }\n  subgraph cluster_c2 { d }\n  { e; f }\n  subgraph cluster_c3 { g }\n}\n",
    );
    // mixed depths, labels and styles, directed and undirected
    pin_fmt(
        "-Tsvg",
        "digraph {\n  subgraph outer {\n    subgraph cluster_a { label=\"CA\"; style=filled; fillcolor=lightgrey; a1 -> a2 }\n    subgraph mid { subgraph cluster_b { label=\"CB\"; b1 } }\n  }\n  subgraph cluster_c { label=\"CC\"; c1; subgraph inner { subgraph cluster_d { label=\"CD\"; d1 } } }\n  x -> y\n}\n",
    );
    pin_fmt(
        "-Tplain",
        "digraph {\n  subgraph outer {\n    subgraph cluster_a { label=\"CA\"; style=filled; fillcolor=lightgrey; a1 -> a2 }\n    subgraph mid { subgraph cluster_b { label=\"CB\"; b1 } }\n  }\n  subgraph cluster_c { label=\"CC\"; c1; subgraph inner { subgraph cluster_d { label=\"CD\"; d1 } } }\n  x -> y\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  subgraph cluster_top { subgraph cluster_inner { subgraph cluster_leaf { l1 } } }\n  z\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "graph { subgraph clus { subgraph cluster_x { a } } subgraph cluster_y { b } }\n",
    );
}

// ---------------------------------------------------------------------------
// A5 — the emitted cluster id is `clust<AGSEQ>`: the subgraph's *creation*
// sequence per main graph (getObjId, emit.c:229-247), not a per-emit-walk
// counter
// ---------------------------------------------------------------------------

/// The weed-A discriminating input: a non-cluster subgraph created before a
/// cluster shifts C's AGSEQ but not the port's old per-walk counter — ref
/// emits `clust2` here, the base port `clust1`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_emit_id_is_creation_agseq() {
    pin_fmt(
        "-Tsvg",
        "graph {\n  {rank=same; d}\n  subgraph cluster_7 { b }\n}\n",
    );
    pin_fmt(
        "-Tplain",
        "graph {\n  {rank=same; d}\n  subgraph cluster_7 { b }\n}\n",
    );
}

/// The same class over the weed-A fuzz seeds (the anonymous `{ … }` and
/// `subgraph cluster_N { … }` creations interleave): each pin's cluster ids
/// shifted on the base port.  Whole bytes — the portlabel / flat-label
/// divergences these seeds also carried have landed.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_emit_id_fuzz_seeds() {
    pin_fmt(
        "-Tsvg",
        concat!(
            "graph {\n",
            "  rankdir=RL\n",
            "  c -- c [taillabel=\"t\"];\n",
            "  a -- a [constraint=false,style=dotted];\n",
            "  d -- b;\n",
            "  {rank=same; d}\n",
            "  subgraph cluster_7 { b }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "digraph {\n",
            "  rankdir=LR\n",
            "  c -> a [constraint=false];\n",
            "  c -> c [constraint=false,taillabel=\"t\"];\n",
            "  a -> c [color=blue];\n",
            "  b -> a [constraint=false,color=red,headlabel=\"h\"];\n",
            "  b -> a [color=blue,taillabel=\"t\"];\n",
            "  b -> b [label=\"x\"];\n",
            "  c -> b;\n",
            "  {rank=same; c; b}\n",
            "  subgraph cluster_8 { a }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "digraph {\n",
            "  b -> b [constraint=false,style=bold];\n",
            "  b -> b [taillabel=\"t\"];\n",
            "  a -> a [label=\"tail\"];\n",
            "  b -> b [label=\"x\",taillabel=\"t\"];\n",
            "  b -> a [constraint=false];\n",
            "  b -> b [constraint=false,headlabel=\"h\",taillabel=\"t\"];\n",
            "  b -> a [headlabel=\"h\"];\n",
            "  b -> b [color=green];\n",
            "  a -> a [label=\"mid\",headlabel=\"h\"];\n",
            "  b -> a [label=\"x\"];\n",
            "  a -> a [label=\"mid\"];\n",
            "  b -> a [color=blue,style=bold,taillabel=\"t\"];\n",
            "  { a }\n",
            "  subgraph cluster_7 { b; a }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "strict graph {\n",
            "  ranksep=0.95\n",
            "  a -- d;\n",
            "  f -- e;\n",
            "  e -- d [taillabel=\"t\"];\n",
            "  c -- g [color=blue,style=dashed];\n",
            "  { e; b }\n",
            "  subgraph cluster_5 { f; b }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "graph {\n",
            "  b -- c [label=\"tail\"];\n",
            "  a -- b [color=blue,style=bold];\n",
            "  a -- c;\n",
            "  d -- e;\n",
            "  e -- e [label=\"x\"];\n",
            "  b -- b;\n",
            "  a -- a [label=\"mid\",constraint=false];\n",
            "  {rank=sink; a; b; d}\n",
            "  subgraph cluster_8 { c }\n",
            "}\n",
        ),
    );
}

// ---------------------------------------------------------------------------
// A7 — node `xlabel` on the SVG emit path (the stale M0 refusal is gone; the
// >64-objects NODECARD refusal of common/xlabel.rs is C's real shape and
// stays)
// ---------------------------------------------------------------------------

/// A node `xlabel` renders at the solver's position inside the node group
/// (emit.c:1829-1830, `ND_xlabel(n) && ND_xlabel(n)->set`).  Before the fix
/// the port refused every non-empty node xlabel on the render path (rc 1,
/// zero stdout) although the engine's `xlp` row was already byte-exact.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn node_xlabel_renders_on_svg() {
    pin_fmt("-Tsvg", "digraph{ a [xlabel=\"x\"]; a -> b }");
    // the weed-A probe pair: a directed and an undirected graph (the latter
    // through the dot engine)
    pin_fmt("-Tsvg", "digraph{ a [xlabel=\"x\"]; b [xlabel=\"y\"]; a -> b; b -> c; c -> a }");
    pin_fmt("-Tsvg", "graph{ a [xlabel=\"x\"] b [xlabel=\"y\"]; a -- b }");
    // the solver's crowded case and the record-shape group (the xlabel draw
    // sits outside the shape gencode, so a record draws it too)
    pin_fmt(
        "-Tsvg",
        "digraph{ a [xlabel=\"x\"]; b [xlabel=\"x\"]; c [xlabel=\"x\"]; a->b; b->c; c->a; a->c }",
    );
    pin_fmt(
        "-Tsvg",
        "digraph{ a [shape=record,label=\"r1|x1|r2\",xlabel=\"x\"]; a->b }",
    );
    // an xlabel the solver could not place stays undrawn
    pin_fmt("-Tsvg", "digraph{ a [xlabel=\"x\",forcelabels=false]; a -> b }");
    // an invisible node returns before emit_begin_node — no xlabel either
    pin_fmt("-Tsvg", "digraph{ a [style=invis,xlabel=\"x\"]; a->b }");
}



