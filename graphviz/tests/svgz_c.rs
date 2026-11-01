//! The compressed svg device (`-Tsvgz`) — the svg core's page inside C's
//! hand-built gzip container.
//!
//! `gvrender_core_svg.c:823-840` registers `svgz` as a *device* whose
//! dependency is the `svg` render plugin, and `gvdevice.c:160-186`/`:341-386`
//! wrap the page in a member with a fixed 10-byte header (zero mtime, so the
//! output is reproducible) and a CRC-32 + length trailer.
//!
//! The container is reproduced exactly; the deflate *body* is not, because no
//! Rust encoder can be asked for zlib's `MAX_MEM_LEVEL` of 9 (flate2 pins 8,
//! which moves the block boundaries).  These tests pin that contract: header,
//! trailer and decompressed payload always match, the body does not, and the
//! 101-round finalize cap truncates large pages exactly where C truncates.

#![cfg(feature = "svgz")]

use std::io::{Read, Write};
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

/// One gzip member's fixed fields: the 10-byte header and the 8-byte trailer.
fn container_edges(b: &[u8]) -> (Vec<u8>, Vec<u8>) {
    assert!(b.len() >= 18, "not a gzip member: {} bytes", b.len());
    (b[..10].to_vec(), b[b.len() - 8..].to_vec())
}

fn gunzip(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(b)
        .read_to_end(&mut out)
        .expect("decompress");
    out
}
#[test]
fn the_container_is_the_header_the_trailer_and_a_deflate_body() {
    let src = b"digraph G { a -> b; }\n";
    let svg = run_dot(&["-Tsvg"], src);
    let svgz = run_dot(&["-Tsvgz"], src);
    assert_eq!(svgz.status.code(), Some(0));
    assert_eq!(svgz.stderr, b"");
    // gvdevice.c:42-44 — magic, Z_DEFLATED, zero flags, zero mtime, zero
    // xflags, OS_CODE (0x03 for a Unix build)
    assert_eq!(
        &svgz.stdout[..10],
        &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3],
        "fixed gzip header"
    );
    // the payload is the svg page, byte for byte
    assert_eq!(gunzip(&svgz.stdout), svg.stdout, "payload is the svg page");
    // gvdevice.c:371-386 — CRC-32 and length, little-endian
    let trailer = &svgz.stdout[svgz.stdout.len() - 8..];
    let len = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    assert_eq!(len as usize, svg.stdout.len(), "ISIZE is the payload length");
}
#[test]
fn each_graph_is_its_own_member() {
    // C finalizes a job per graph (gvdevice_finalize), so two digraphs produce
    // two concatenated members rather than one stream.
    let a = b"digraph A { a -> b }\n";
    let b = b"digraph B { c -> d }\n";
    let out = run_dot(&["-Tsvgz"], [a.as_slice(), b.as_slice()].concat().as_slice());
    assert_eq!(out.status.code(), Some(0));
    let mut members = 0;
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut rest: &[u8] = &out.stdout;
    while !rest.is_empty() {
        assert_eq!(&rest[..2], &[0x1f, 0x8b], "member {} magic", members);
        // a bufread decoder consumes exactly one member and hands back the
        // rest, which is the next member
        let mut d = flate2::bufread::GzDecoder::new(rest);
        let mut page = Vec::new();
        d.read_to_end(&mut page).expect("decompress");
        rest = d.into_inner();
        pages.push(page);
        members += 1;
    }
    assert_eq!(members, 2, "two graphs, two members");
    // each member is that graph's own page
    assert_eq!(pages[0], run_dot(&["-Tsvg"], a).stdout, "first page");
    assert_eq!(pages[1], run_dot(&["-Tsvg"], b).stdout, "second page");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn svgz_matches_the_reference_container() {
    let Some(dot) = oracle() else { return };
    for src in [
        "digraph G { a -> b; }\n",
        "digraph { rankdir=LR; a [shape=box, style=filled, fillcolor=lightblue]; a -> b -> c; }\n",
        "graph { a -- b -- c -- a }\n",
        "digraph A { a -> b }\ndigraph B { c -> d }\n",
    ] {
        let mine = run_dot(&["-Tsvgz"], src.as_bytes());
        let theirs = run_ref(&dot, &["-Tsvgz"], src.as_bytes());
        assert_eq!(mine.status.code(), theirs.status.code(), "{}", src);
        assert_eq!(
            container_edges(&mine.stdout),
            container_edges(&theirs.stdout),
            "header/trailer for {}",
            src
        );
        assert_eq!(
            gunzip(&mine.stdout),
            gunzip(&theirs.stdout),
            "payload for {}",
            src
        );
        // the deflate body itself is not reproducible (memLevel 9 vs 8); the
        // container and the payload above are the whole contract
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn svgz_output_file_takes_only_the_first_graph() {
    // Every format routes `-o` to the first rendering graph only
    // (gvdevice_close clears the filename), and svgz is no exception: the
    // first member lands in the file, the second on stdout.
    let Some(dot) = oracle() else { return };
    let dir = std::env::temp_dir().join(format!("svgz-o-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let src = b"digraph A { a -> b }\ndigraph B { c -> d }\n";
    let mut seen = Vec::new();
    for (i, bin) in [env!("CARGO_BIN_EXE_dot").to_string(), dot.display().to_string()]
        .iter()
        .enumerate()
    {
        let path = dir.join(format!("{i}.svgz"));
        let out = run_in(
            Command::new(bin),
            &["-Tsvgz", "-o", path.to_str().expect("utf8")],
            src,
        );
        assert_eq!(out.status.code(), Some(0), "{}", bin);
        let file = std::fs::read(&path).expect("output file");
        // one member in the file, one member on stdout
        assert_eq!(&file[..2], &[0x1f, 0x8b], "{}: file is a member", bin);
        assert_eq!(&out.stdout[..2], &[0x1f, 0x8b], "{}: stdout is a member", bin);
        seen.push((file, out.stdout));
    }
    assert_eq!(
        container_edges(&seen[0].0),
        container_edges(&seen[1].0),
        "file member header/trailer"
    );
    assert_eq!(gunzip(&seen[0].0), gunzip(&seen[1].0), "file payload");
    assert_eq!(gunzip(&seen[0].1), gunzip(&seen[1].1), "stdout payload");
    std::fs::remove_dir_all(&dir).ok();
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn large_pages_hit_the_finalize_cap_like_the_reference() {
    // gvdevice_finalize allows 101 rounds of a 117-byte buffer, so a page
    // whose deflate tail does not fit is truncated at 10 + 101*117 bytes and
    // the run exits 1 with "deflation finish problem 0 cnt=102"
    // (gvdevice.c:341-370).  A 300-node graph is well past that.
    let Some(dot) = oracle() else { return };
    let mut src = String::from("digraph G {\n");
    for i in 0..300 {
        src.push_str(&format!("n{i} [label=\"node number {i} with a label\"];\n"));
    }
    for i in 0..299 {
        src.push_str(&format!("n{i} -> n{};\n", i + 1));
    }
    src.push_str("}\n");
    let mine = run_dot(&["-Tsvgz"], src.as_bytes());
    let theirs = run_ref(&dot, &["-Tsvgz"], src.as_bytes());
    assert_eq!(theirs.status.code(), Some(1), "reference truncates");
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        "Error: deflation finish problem 0 cnt=102\n"
    );
    assert_eq!(mine.status.code(), Some(1), "the port truncates too");
    assert_eq!(mine.stderr, theirs.stderr, "same message");
    assert_eq!(
        mine.stdout.len(),
        theirs.stdout.len(),
        "both stop at the cap"
    );
    assert_eq!(&mine.stdout[..10], &theirs.stdout[..10], "same header");
    // no trailer: the stream never finished, so a strict decoder reports the
    // truncation while the prefix still decompresses
    let mut partial = Vec::new();
    let truncated = flate2::read::GzDecoder::new(&mine.stdout[..])
        .read_to_end(&mut partial)
        .is_err();
    assert!(truncated, "truncated member has no trailer");
    assert!(!partial.is_empty(), "the prefix still decompresses");
}

