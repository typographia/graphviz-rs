//! Graph layers (`layers`/`layerselect`/`layer`) — C's emit-side
//! pagination (emit.c:932-1188).
//!
//! A layer is not a layout input: the engines place every object once and the
//! `layer` attribute only filters what each output page draws.  These pins
//! cover the four pieces the port has to reproduce:
//!
//! * svg/svgz/svg_inline/pov declare `GVDEVICE_DOES_LAYERS`, so the walk runs
//!   once per layer, each page is wrapped in `<g class="layer">` (svg) or
//!   `//*** begin_layer` (pov), and every object id on a page past the first
//!   gains the `<layer>_` prefix;
//! * every other device warns `layers not supported in <lang> output` and
//!   prints one page with no filter;
//! * `layerselect` picks (and filters to) a subset, even on a device without
//!   layer support;
//! * `layers=""` tokenises to zero layers and C emits no page at all.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

fn oracle() -> Option<PathBuf> {
    let path = under_cross_validate(&["ref-root", "bin", "dot"]);
    if path.is_none() {
        eprintln!("skipping oracle check: cross-validate/ref-root/bin/dot not found");
    }
    path
}

fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write");
    child.wait_with_output().expect("wait")
}

fn run_dot(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

fn run_ref(dot: &Path, args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(dot), args, stdin)
}

fn assert_same(args: &[&str], source: &str) {
    let Some(dot) = oracle() else { return };
    let ours = run_dot(args, source.as_bytes());
    let theirs = run_ref(&dot, args, source.as_bytes());
    assert_eq!(
        ours.status.code(),
        theirs.status.code(),
        "{args:?} rc\n{source}"
    );
    assert_eq!(
        String::from_utf8_lossy(&ours.stdout),
        String::from_utf8_lossy(&theirs.stdout),
        "{args:?} stdout\n{source}"
    );
    assert_eq!(
        String::from_utf8_lossy(&ours.stderr),
        String::from_utf8_lossy(&theirs.stderr),
        "{args:?} stderr\n{source}"
    );
}

const THREE_LAYERS: &str = "digraph G {\n  layers=\"a:b:c\";\n  n1 [layer=a];\n  n2 [layer=b];\n  n3;\n  n4 [layer=c];\n  n1 -> n2 [layer=b];\n  n2 -> n3;\n  n3 -> n4;\n}\n";

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn svg_wraps_each_layer_and_prefixes_ids() {
    // svg_begin_layer (:290-305) opens `<g id="<layer>" class="layer">`
    // around the page group; getObjId's layerPagePrefix (:196-205) prefixes
    // every object id past layer 1, and svg_begin_node's `idx` (:355-364)
    // appends `_<layer>` to node ids only.
    // -Tsvgz carries the same page bytes inside the gzip container; its
    // compressed body comes from a different encoder, so it is pinned by
    // header/trailer/payload in svgz_c.rs instead.
    for f in ["-Tsvg", "-Tsvg_inline"] {
        assert_same(&["-Kdot", f], THREE_LAYERS);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn devices_without_layers_warn_and_print_one_page() {
    // firstlayer (emit.c:1138-1165): a device without GVDEVICE_DOES_LAYERS
    // warns and forces numLayers to 1, so every object passes the filter and
    // the page carries no layer prefix.
    for f in [
        "-Tplain",
        "-Tplain-ext",
        "-Txdot",
        "-Tjson",
        "-Tjson0",
        "-Tdot_json",
        "-Tdot",
        "-Tgv",
        "-Tcanon",
        "-Tcmap",
        "-Tcmapx",
        "-Timap",
        "-Tismap",
        "-Tfig",
        "-Tpic",
    ] {
        assert_same(&["-Kdot", f], THREE_LAYERS);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn layerselect_picks_layers_and_still_filters() {
    // parse_layerselect (:1013-1031) resolves names, numbers, ranges and
    // `all`; a single selection does NOT warn on a layer-less device but the
    // object filter still runs (probed with -Txdot: only that layer's draws
    // attach).
    for spec in ["a", "b", "a,c", "1-2", "all", "zz"] {
        let src = format!(
            "digraph G {{ layers=\"a:b:c\"; layerselect=\"{spec}\"; n1 [layer=a]; n2 [layer=b]; n3 [layer=c]; n1 -> n2 -> n3 }}\n"
        );
        for f in ["-Tsvg", "-Txdot", "-Tjson", "-Tplain", "-Tpov"] {
            assert_same(&["-Kdot", f], &src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn zero_layers_emit_no_page() {
    // `layers=""` tokenises to nothing: firstlayer sets layerNum = 1 and
    // validlayer compares 1 <= 0, so the page loop never runs.  The writers
    // that open their block per page (map) write nothing at all.
    let src = "digraph G { layers=\"\"; a -> b }\n";
    for f in [
        "-Tsvg",
        "-Tsvg_inline",
        "-Tpov",
        "-Tplain",
        "-Txdot",
        "-Tjson",
        "-Tdot",
        "-Tcmapx",
        "-Timap",
        "-Tpic",
        "-Tfig",
    ] {
        assert_same(&["-Kdot", f], src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pov_prints_layer_banners_and_reseeds_the_z_axis() {
    // pov_begin_layer (:434-439): the banner plus `layerz = layerNum * -10`;
    // pov_end_layer (:441-444) closes it.  Every object's translate z is an
    // offset from that seed, so a wrong seed shifts the whole layer.
    assert_same(&["-Kdot", "-Tpov"], THREE_LAYERS);
    assert_same(
        &["-Kdot", "-Tpov"],
        "digraph G { layers=\"a:b\"; layerselect=\"b\"; a [layer=a]; b [layer=b]; a -> b }\n",
    );
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn json_warns_for_both_of_its_gvcs() {
    // gvrender_core_json.c:44-52 renders through a cloned xdot GVC, and each
    // GVC runs init_layering (emit.c:4218): the two layerselect warnings come
    // out before either "layers not supported" line.
    let src = "digraph G { layers=\"a:b:c\"; layerselect=\"zz\"; a -> b }\n";
    assert_same(&["-Kdot", "-Tjson"], src);
    assert_same(
        &["-Kdot", "-Tjson"],
        "digraph G { layers=\"a:b\"; a [layer=a]; b [layer=b]; a -> b }\n",
    );
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusters_follow_their_layer() {
    // clust_in_layer (emit.c:1621-1635): a cluster with no `layer` of its own
    // is drawn when any of its nodes is, and emit_clusters skips the whole
    // subtree of one that is not (:3792).
    for src in [
        "digraph G { layers=\"a:b\"; subgraph cluster_x { label=\"X\"; n1 [layer=a]; n2 [layer=b]; n1 -> n2 } }\n",
        "digraph G { layers=\"a:b\"; subgraph cluster_x { layer=b; n1; n2; n1 -> n2 } }\n",
        "digraph G { layers=\"a:b\"; subgraph cluster_x { label=\"X\"; subgraph cluster_y { n1 [layer=a]; } n2 [layer=b]; } }\n",
    ] {
        for f in ["-Tsvg", "-Tpov", "-Txdot", "-Tcmapx"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn the_separators_are_sets_of_characters() {
    // parse_layers (:1039-1076): `layersep` defaults to ":\\t " and every
    // character in it splits; a character shared with `layerlistsep` drops
    // the list separator with a warning.
    for src in [
        "digraph G { layers=\"a b\"; a -> b }\n",
        "digraph G { layers=\"a\\tb\"; a -> b }\n",
        "digraph G { layersep=\":\"; layerlistsep=\";\"; layers=\"a:b:c\"; layerselect=\"a;c\"; a [layer=a]; b [layer=b]; c [layer=c]; a -> b -> c }\n",
        "digraph G { layersep=\",:;\"; layerlistsep=\",\"; layers=\"a:b\"; a -> b }\n",
        "digraph G { layers=\"a:b\"; graph [href=\"http://g\"]; a [layer=a]; b [layer=b]; a -> b }\n",
    ] {
        for f in ["-Tsvg", "-Txdot", "-Tpov"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn every_layer_spelling_matches_the_reference() {
    // A sweep over the attribute space rather than hand-picked cases: the
    // token list, every layerselect shape (name, number, range, `all`, a
    // miss) and the five devices that show the three behaviours (wrapped
    // pages, filtered single page, warning-only).
    for layers in ["a", "a:b", "a:b:c", "a b", "a,b", "", "x:y"] {
        for sel in [
            None,
            Some("a"),
            Some("b"),
            Some("a,c"),
            Some("1-2"),
            Some("all"),
            Some("zz"),
            Some("2-"),
        ] {
            let select = match sel {
                Some(s) => format!(" layerselect=\"{s}\";"),
                None => String::new(),
            };
            let src = format!(
                "digraph G {{ layers=\"{layers}\";{select} n1 [layer=a]; n2 [layer=b]; n3 [layer=c]; n1 -> n2 -> n3 }}\n"
            );
            for f in ["-Tsvg", "-Txdot", "-Tpov", "-Tjson", "-Tplain"] {
                assert_same(&["-Kdot", f], &src);
            }
        }
    }
}
