//! The T4 mincross-phase oracle pins: inputs whose first activation is
//! `dot_mincross` (dotinit.c:312) — cluster expansion (`interclexp`/
//! `map_path`), the class2 backward-shadow walk that mincross's second
//! `class2` pass reshapes, and edge-label virtual nodes in the crossing
//! order — byte-compared against the reference binary.
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent** — a skip that can pass silently is a fake gate.  These run with
//! the deep sweep: `cargo test -- --ignored`.
//!
//! Every pin re-runs the oracle live, so a drift is caught on both sides.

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
    under_cross_validate(&["ref-root", "bin", "dot"])
        .expect("the reference dot is required for the T4 mincross pins (cross-validate/ref-root/bin/dot absent)")
}

/// Runs `dot` (either binary) with `-Tcanon`, feeding `src` on stdin;
/// returns stdout.
fn run_canon(bin: &Path, src: &str) -> Vec<u8> {
    let mut child = Command::new(bin)
        .arg("-Tcanon")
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
    assert!(
        out.status.success(),
        "{:?} failed: {}",
        bin,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// The pin: our `-Tcanon` bytes equal the oracle's for `src`.
fn pin(src: &str) {
    let expected = run_canon(&oracle(), src);
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-Tcanon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn our dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait our dot");
    let got = out.stdout;
    assert!(
        out.status.success(),
        "our dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(&expected),
        "canon bytes diverge from the oracle for {src:?}"
    );
}

/// `rank=same` sets plus a cycle of labeled edges — the RULEBOOK §10 item 11
/// pin.  Labels on rank-spanning edges create label virtual nodes
/// (`label_vnode`, class2.c:20-36) that the crossing order must place; the
/// cycle forces a backward edge through the same ranks.  The full
/// `fix_label_order` bite (`checkLabelOrder`, mincross.c:298, called from
/// flat.c:332) lands with T6's flat.c wiring — this pin covers the
/// label-vnode ordering mincross itself performs.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn label_cycle_rank_same_canon_matches_oracle() {
    pin("digraph{{rank=same; b; d} {rank=same; c; e} b -> c [label=\"1\"]; d -> e [label=\"2\"]; c -> b [label=\"3\"];}\n");
}

/// Labeled cycle with one `rank=same` member — a second label-placement
/// shape (labels at rank 1 of a 3-rank ladder).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn labeled_cycle_with_rank_same_member_canon_matches_oracle() {
    pin("digraph{a -> b [label=\"x\"]; b -> c [label=\"y\"]; c -> a [label=\"z\"]; {rank=same; a; c}}\n");
}

/// Parallel labeled edges between two `rank=same` sets, closed by an
/// unlabeled reverse pair — labels for *flat* edges stay T6; these span
/// ranks, so mincross orders the label vnodes.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn parallel_labeled_edges_rank_sets_canon_matches_oracle() {
    pin("digraph{{rank=same; a; d} {rank=same; b; e} a -> b [label=\"L\"]; d -> e [label=\"R\"]; b -> a; e -> d;}\n");
}

/// Regression pin for the T4-integration class2 fix (RULEBOOK §6 ledger
/// item 27): the backward-edge shadow walk (class2.c:279-281) must proceed
/// only when `aghead(opp) == agtail(e)`.  A transcribed `==`/`!=`
/// inversion early-chained every third-node out-edge of a backward edge's
/// head; this minimized fuzz case (two rank-equal nodes, `e -> b` reachable
/// from the head of backward `c -> e`) panicked in `make_chain`'s
/// post-condition before the fix.  Full fuzz input: canon_fuzz.rs seed
/// `0x5EED600D + i`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn class2_shadow_backward_edge_regression() {
    pin(concat!(
        "strict digraph {\n",
        "{ subgraph \"s 1\" { { e []; e -> b; d c; d -> c; c -> e; } { e -> d; b d; graph [minlen=1, label=\"\\N\"]; rank=same; } e -> d; } b -> d; d -> b; }\n",
        "}\n",
    ));
}

/// Cluster expansion (`expand_cluster` → `interclexp` → `map_path`,
/// cluster.c:74-139): a 2-cycle between two clusters.  `map_path`'s chain
/// walk reads `ND_out(aghead(ve)).list[0]` on the final iteration after the
/// chain is consumed — C's calloc-zeroed slot (types.h:267) makes that a
/// benign dead read; the port advances only under the loop condition
/// (cluster.rs, T4 integration).  The earlier `ED_count > 1` shared-chain
/// branch runs when both cross edges share ranks, exercised here by the
/// two `x -> …` roots plus the mirrored cycle.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn interclust_cycle_canon_matches_oracle() {
    pin(concat!(
        "digraph G {\n",
        "\tsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\n",
        "\tsubgraph cluster_c1 {b0 -> b1 -> b2 -> b3;}\n",
        "\tx -> a0;\n",
        "\tx -> b0;\n",
        "\ta1 -> b3;\n",
        "\tb3 -> a1;\n",
        "}\n",
    ));
}

/// AD-3 (the random-corpus dot panic wave): the multi-component class the
/// witness's randiff corpus found (`g004.gv` — three components, `nodesep=1`,
/// a `weight=0` edge, mixed shapes).  C orders the per-component windows with
/// WINDOW-LOCAL `ND_order` stamps (install_in_rank, mincross.c:1163, inside
/// init_mccomp's advanced window, mincross.c:423-433) — the debug pin used
/// to demand the cluster form's root coordinates (cluster.c:236-242) and
/// tripped `ND_order == window base + slot` on the second component.  The
/// layout bytes were and are exact; the pins freeze the class.
///
/// Every leg is byte-compared in all three structural formats, exit 0 both
/// sides (the reference's rc 0 is the oracle the panic used to deny).
fn ad3_pin(src: &str) {
    for fmt in ["canon", "svg", "plain"] {
        let run = |bin: &Path| {
            let mut child = Command::new(bin)
                .arg("-Kdot")
                .arg(format!("-T{fmt}"))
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
            child.wait_with_output().expect("wait dot")
        };
        let expected = run(&oracle());
        assert!(
            expected.status.success(),
            "oracle rc != 0 for {fmt}: {}",
            String::from_utf8_lossy(&expected.stderr)
        );
        let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
        assert!(
            got.status.success(),
            "our dot rc != 0 for {fmt}: {}",
            String::from_utf8_lossy(&got.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "{fmt} bytes diverge from the oracle"
        );
    }
}

/// The g004 reproducer verbatim.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_random_reproducer() {
    ad3_pin(concat!(
        "graph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n7 [shape=box];\n",
        "  n8 [shape=ellipse, regular=true];\n",
        "  n8 -- n6;\n",
        "  n8 -- n11;\n",
        "  n11 -- n7;\n",
        "  n11 -- n8;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n17 -- n15 [weight=0];\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "}\n",
    ));
}

/// Nearby form: the weight=0 edge dropped (no constrained flat edge; the
/// component advance and the reorder pin stay).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_no_weight0() {
    ad3_pin(concat!(
        "graph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "}\n",
    ));
}

/// Nearby form: nodesep dropped, self-loop added, a fourth single-node
/// component (a deeper first-component advance before the trip rank).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_four_components() {
    ad3_pin(concat!(
        "graph G {\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n17 -- n15 [weight=0];\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "  n11 -- n11;\n",
        "  z1;\n",
        "}\n",
    ));
}

/// Nearby form: the same shape spelled directed (the component phase and
/// its local stamps are spelling-independent).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_directed() {
    ad3_pin(concat!(
        "digraph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -> n4;\n",
        "  n4 -> n1 [weight=7];\n",
        "  n2 -> n1;\n",
        "  n3 -> n2;\n",
        "  n16 -> n17;\n",
        "  n15 -> n12;\n",
        "  n17 -> n12;\n",
        "  n15 -> n14;\n",
        "  n17 -> n15 [weight=0];\n",
        "  n14 -> n17;\n",
        "  n17 -> n13;\n",
        "  n12 -> n15;\n",
        "  n13 -> n16;\n",
        "  n16 -> n14;\n",
        "  n14 -> n12;\n",
        "  n13 -> n15;\n",
        "}\n",
    ));
}

/// AD-5 (the cross-cluster flat-edge fan): four random-corpus graphs
/// (committed under `cross-validate/c_harness/`) whose `-Kdot` svg/plain
/// splines diverged — the port's interclexp passed the CLUSTER graph to
/// `flat_edge` (cluster.c:193), arming that cluster's
/// `GD_has_flat_edges` and so running flat_reorder's LR-fix in a cluster
/// pass C never runs it in; the pass's flat_rev merge_oneway'd a
/// cross-cluster flat pair and the shared main edge fanned what C draws
/// as two overlapping straight lines.  Each fixture is byte-compared
/// against the oracle in svg + plain (canon was already identical — the
/// divergence is spline geometry only).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad5_cross_cluster_flat_edge_fixtures() {
    let dir = under_cross_validate(&["c_harness"]).expect("c_harness fixtures");
    for base in ["g038.gv", "g132.gv", "g143.gv", "g154.gv"] {
        let src = std::fs::read_to_string(dir.join(base)).expect("fixture read");
        for fmt in ["svg", "plain"] {
            let run = |bin: &Path| {
                let mut child = Command::new(bin)
                    .arg("-Kdot")
                    .arg(format!("-T{fmt}"))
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
                child.wait_with_output().expect("wait dot")
            };
            let expected = run(&oracle());
            assert!(
                expected.status.success(),
                "oracle rc != 0 for {base} {fmt}: {}",
                String::from_utf8_lossy(&expected.stderr)
            );
            let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
            assert!(
                got.status.success(),
                "our dot rc != 0 for {base} {fmt}: {}",
                String::from_utf8_lossy(&got.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&got.stdout),
                String::from_utf8_lossy(&expected.stdout),
                "{fmt} bytes diverge from the oracle for {base}"
            );
        }
    }
}

/// AD-6 (the tailport pair): `n2 -> n1 [tailport=w]; n1 -> n2;` — an
/// opposite rank-spanning pair whose ports_eq fails (the tailport breaks
/// the match), so class2 keeps the two chains separate; the divergence
/// was in dotsplines' regular-edge routing (the bend geometry), traced to
/// edge_cmp_ports' BWDEDGE normalization reading a stale tree_index.  The
/// two-line form is the committed fixture cross-validate/c_harness/
/// g197.gv's content; here it plus three neighboring forms are
/// byte-compared in svg + plain.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad6_tailport_pair_fixtures() {
    let cases = [
        // the minimized reproducer
        "digraph r{\nn2 -> n1 [tailport=w];\nn1 -> n2;\n}",
        // no tailport: ports_eq succeeds, the pair merges into one chain
        "digraph r{\nn2 -> n1;\nn1 -> n2;\n}",
        // head-port compass spelling: same shape, other side
        "digraph r{\nn2 -> n1 [headport=e];\nn1 -> n2;\n}",
        // a third edge joining the pair
        "digraph r{\nn2 -> n1 [tailport=w];\nn1 -> n2;\nn0 -> n1;\n}",
    ];
    for src in cases {
        for fmt in ["svg", "plain"] {
            let run = |bin: &Path| {
                let mut child = Command::new(bin)
                    .arg("-Kdot")
                    .arg(format!("-T{fmt}"))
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
                child.wait_with_output().expect("wait dot")
            };
            let expected = run(&oracle());
            assert!(
                expected.status.success(),
                "oracle rc != 0: {}",
                String::from_utf8_lossy(&expected.stderr)
            );
            let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
            assert!(
                got.status.success(),
                "our dot rc != 0: {}",
                String::from_utf8_lossy(&got.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&got.stdout),
                String::from_utf8_lossy(&expected.stdout),
                "{fmt} bytes diverge from the oracle for {src:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// realFillRanks' filler nodes (mincross.c:967-1002)
// ---------------------------------------------------------------------------

/// The filler arm — the last loud `UnimplementedFeature` refusal on the dot
/// path until this wave.  `newrank=true` ranks through the dot2 constraint
/// graph, so a cluster can own ranks it has neither a node nor an edge on;
/// `realFillRanks` then creates a real, small model node on each such rank
/// (`_new_rank`, mincross.c:988-999) so the cluster's skeleton can span it.
///
/// The filler changes the cluster's width and every downstream coordinate,
/// so the pin compares the whole `-Tcanon` page: one gap, two clusters
/// sharing the gap rank, a nested cluster, two gaps in one cluster, and a
/// flipped layout with edge labels on the crossing edges.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_filler_nodes_canon_matches_oracle() {
    pin("digraph G { newrank=true; subgraph cluster_a { a; b; } a -> x; x -> b; }\n");
    pin(
        "digraph G { newrank=true; subgraph cluster_a { a; b; } subgraph cluster_c { c; d; } \
         a -> x; x -> b; c -> x; x -> d; }\n",
    );
    pin("digraph G { newrank=true; subgraph cluster_a { a; subgraph cluster_b { b; } } a -> x; x -> b; }\n");
    pin("digraph G { newrank=true; subgraph cluster_a { a; b; c; } a -> x; x -> b; b -> z; z -> c; }\n");
    pin(
        "digraph G { newrank=true; rankdir=LR; subgraph cluster_a { a; b; } \
         a -> x [label=\"e1\"]; x -> b [label=\"e2\"]; }\n",
    );
}

/// Runs `-Tplain` on stdin and returns (exit code, stdout, stderr) — the
/// pin shape the `prerror` lines need (they are stderr-only).
fn run_plain(bin: &Path, src: &str) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let mut child = Command::new(bin)
        .arg("-Tplain")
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
    (out.status.code(), out.stdout, out.stderr)
}

/// `prerror` (shortest.c:26-27) — the pathplan library's raw stderr line.
/// The filler arm made this class reachable: the extra cluster width pushes
/// an edge's constraint polygon into a shape `Ptriangulate` cannot ear-clip,
/// and C prints `lib/pathplan/shortest.c:333: triangulation failed` plus
/// `:203: cannot find triangle path` before falling back to a straight line.
/// Both binaries must print the same bytes AND the same route.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_filler_pathplan_errors_match_oracle() {
    let src = "digraph G { newrank=true; subgraph cluster_1 { c1_0; c1_1; c1_2; c1_3 } \
               x1 -> x2; c0_0 -> x0; c1_0 -> x0; x2 -> c1_3; \
               { rank=same; c0_0; x0; } }\n";
    let (rc, out, err) = run_plain(&oracle(), src);
    let (mrc, mout, merr) = run_plain(Path::new(env!("CARGO_BIN_EXE_dot")), src);
    assert_eq!(mrc, rc, "exit code");
    assert_eq!(
        String::from_utf8_lossy(&mout),
        String::from_utf8_lossy(&out),
        "plain page"
    );
    assert_eq!(
        String::from_utf8_lossy(&merr),
        String::from_utf8_lossy(&err),
        "pathplan prerror lines"
    );
}

/// A user-written `_new_rank` subgraph: `agsubg(..., 1)` in `realFillRanks`
/// reuses it, and `removeFill` (dotinit.c:263-271) then deletes its USER
/// nodes as collateral — `removeFill` never distinguishes fillers.  The
/// deletion now rides `delete_node_everywhere` + the live view, so the
/// renderers and the rank walks agree with C's `agdelnode`.
///
/// Excluded (the reference segfaults, so there is no byte oracle): a deleted
/// user node with an incident edge (`subgraph _new_rank {u} a->u`), and a
/// graph whose only node is deleted.  The port takes the named P24 abort for
/// the first; the second publishes an empty page.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn user_new_rank_subgraph_deletion_matches_oracle() {
    let cases = [
        // isolated user node next to a cluster
        "digraph { newrank=true; subgraph cluster_a { a1; a2 } subgraph _new_rank { u } a1->a2 }\n",
        // nested clusters plus two collateral nodes
        "digraph { newrank=true; subgraph cluster_a { a1; a2; subgraph cluster_b { b1 } } \
         subgraph _new_rank { u1; u2 } a1->a2; a2->b1 }\n",
        // the deleted node shares no edge with the rest
        "digraph { newrank=true; subgraph _new_rank { u } a->b; c->d }\n",
        // a cluster with a label, a dead node carrying a label
        "digraph { newrank=true; rankdir=LR; subgraph cluster_a { label=\"A\"; a1->a2 } \
         subgraph _new_rank { u [label=\"dead\"] } }\n",
        // the user subgraph nested inside a cluster
        "digraph { newrank=true; subgraph cluster_c { subgraph _new_rank { u } c1 } a->b }\n",
        // two subgraphs, the second one named differently
        "digraph { newrank=true; subgraph _new_rank { u } subgraph _new_rank2 { w } a->b }\n",
        // phase=1 returns before removeFill, so the node is still there
        "digraph { newrank=true; phase=1; subgraph cluster_a { a1 } subgraph _new_rank { u } a->b }\n",
        // rank=same in the root
        "digraph { newrank=true; rank=same; subgraph _new_rank { u } a->b; {rank=same; a; b} }\n",
    ];
    for src in cases {
        pin(src);
    }
}

/// Runs `-T<fmt>` on stdin and returns (exit code, stdout, stderr).
fn run_fmt(bin: &Path, fmt: &str, src: &str) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let mut child = Command::new(bin)
        .args([fmt])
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
    (out.status.code(), out.stdout, out.stderr)
}

/// `doDot`'s pack branch (dotinit.c:449-504) when it does NOT pack:
/// `ncc <= 1` or a `ratio` adjustment in play both run the plain
/// `dotLayout(g)` (dotinit.c:466-472 / :488-493), and the component
/// subgraphs `cccomps` builds are deleted again (:501-504) - so the bytes
/// equal the same graph without `pack`.  The multi-component pack itself
/// stays a named boundary; this pin holds the gate that decides it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pack_gate_matches_the_reference() {
    let cases = [
        // one component: the margin and mode spellings
        "digraph { pack=8; a->b; b->c }\n",
        "digraph { pack=0; a->b }\n",
        "digraph { pack=t; subgraph cluster_a { label=\"A\"; a1 } a1->b }\n",
        "digraph { pack=true; subgraph cluster_a { a1->a2 } }\n",
        "digraph { packmode=node; subgraph cluster_a { a1->a2 } a2->b }\n",
        "digraph { packmode=graph; rankdir=LR; a->b->c }\n",
        "digraph { packmode=cluster; subgraph cluster_a { a1 } }\n",
        "digraph { packmode=array_c4; a->b }\n",
        // several components, but a ratio kind keeps the plain path
        "digraph { pack=true; ratio=fill; a->b; c->d }\n",
        "digraph { pack=true; ratio=0.5; a->b; c->d }\n",
        "digraph { packmode=array; ratio=expand; a->b; c->d; e }\n",
        // the node-less graph: cccomps reports zero components
        "digraph { pack=true; }\n",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let label = format!("{fmt} {src:?}");
            let expected = run_fmt(&oracle(), fmt, src);
            let got = run_fmt(env!("CARGO_BIN_EXE_dot").as_ref(), fmt, src);
            assert_eq!(got.0, expected.0, "exit code diverges for {label}");
            assert_eq!(
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&expected.1),
                "stdout diverges for {label}"
            );
            assert_eq!(
                String::from_utf8_lossy(&got.2),
                String::from_utf8_lossy(&expected.2),
                "stderr diverges for {label}"
            );
        }
    }
}

/// `doDot`'s MULTI-COMPONENT pack (dotinit.c:473-487): `ncc > 1` with
/// `R_NONE` runs a full `dotLayout(sg)` per component and then
/// attachPos/packSubgraphs/resetCoord/copyClusterInfo.  The shapes pin the
/// seams the wave had to get right: the per-component record init
/// (`initSubg`'s fresh `Agraphinfo_t` — no `size`/`page`/`showboxes`,
/// `GD_has_labels` 0 so no edge-label vnodes), the layout-graph-scoped
/// walks (`rank=same` order, ortho's maze), the shared-node double shift,
/// `clip_and_install`'s growth of the MAIN root's box, the duplicate
/// cluster projection (a node claimed by two non-nested clusters) and
/// `translate_bb` walking `GD_clust` (duplicates included).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pack_multi_components_match_the_reference() {
    let cases = [
        // the smallest pack: two isolated one-edge components
        "digraph { pack=true; a->b; c->d; }\n",
        // three components, uneven sizes
        "digraph { pack=true; a->b; c->d; e->f; }\n",
        "digraph { pack=true; a->b->c; x->y; }\n",
        // isolated nodes join their own components
        "digraph { pack=true; a; b; c->d; }\n",
        "digraph { pack=true; a; b; c; }\n",
        // edge labels: GD_has_labels(main) is set, but the component's own
        // record is 0, so class2 builds no label vnodes in the pack branch
        "digraph { pack=true; a->b [label=\"x\"]; c->d [label=\"y\"]; }\n",
        // clusters project into every component that holds one of their
        // nodes; nested clusters carry the tree copy
        "digraph { pack=true; subgraph cluster_a { u; v; u->v; } a->b->c; }\n",
        "digraph { pack=true; subgraph cluster_a { u; v; u->v; } subgraph cluster_b { x; y; x->y; } }\n",
        "digraph { pack=true; subgraph cluster_o { subgraph cluster_i { m; n; } m->n; } a->b->c->d; }\n",
        "digraph { pack=true; subgraph cluster_a { label=\"AA\"; u; v; u->v; } a->b->c; }\n",
        // a node claimed by two non-nested clusters: the collision line, the
        // duplicate projection (copyClusterInfo lists the cluster twice) and
        // translate_bb's per-entry translation
        "digraph { pack=true; subgraph cluster_a { x; } subgraph cluster_b { x; y; } x->y; }\n",
        // the layout graph's own walks: rank=same ordering, LR rankdir, ortho
        "digraph { pack=true; {rank=same; a; b;} a->c; b->c; x->y->z; }\n",
        "digraph { rankdir=LR; pack=true; a->b; c->d; }\n",
        "digraph { pack=true; splines=ortho; a->b; c->d; }\n",
        // pack modes over several components
        "digraph { pack=true; packmode=node; a->b; c->d; }\n",
        "digraph { pack=true; packmode=graph; a->b; c->d; }\n",
        "digraph { pack=true; packmode=cluster; a->b; c->d; }\n",
        "digraph { pack=true; packmode=\"array\"; a->b; c->d; e->f; g->h; }\n",
        // packmode=aspect: putGraphs returns NULL (pack.c:925-927), so
        // packSubgraphs skips compute_bb and the main root keeps exactly
        // the box clip_and_install grew on it
        "digraph { pack=true; packmode=\"aspect\"; a->b; c->d; e->f; }\n",
        // phase=1 stops each component after rank: only the component's own
        // nodes get the rank attribute
        "digraph { pack=true; phase=1; a->b; c->d; }\n",
        // newrank / compound / concentrate over components
        "digraph { newrank=true; pack=true; a->b; c->d; }\n",
        "digraph { compound=true; pack=true; a->b; c->d; }\n",
        "digraph { concentrate=true; pack=true; a->b; c->d; }\n",
        // self loops and parallels
        "digraph { pack=true; a->a; c->d; }\n",
        "digraph { pack=true; a->b; a->b; c->d; }\n",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let label = format!("{fmt} {src:?}");
            let expected = run_fmt(&oracle(), fmt, src);
            let got = run_fmt(env!("CARGO_BIN_EXE_dot").as_ref(), fmt, src);
            assert_eq!(got.0, expected.0, "exit code diverges for {label}");
            assert_eq!(
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&expected.1),
                "stdout diverges for {label}"
            );
            assert_eq!(
                String::from_utf8_lossy(&got.2),
                String::from_utf8_lossy(&expected.2),
                "stderr diverges for {label}"
            );
        }
    }
}
