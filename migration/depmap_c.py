#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Deterministic dependency mapper for the Graphviz 16.1.0 C tree.

Adapted from the code-migration kit's scripts/depmap_c.py for this codebase's
include conventions (run against the reference tree's lib/, e.g.
~/src.svg/graphviz-16.1.0/lib). Differences from the starter:

- Source set = **git-tracked** files under root (checked-in build inputs:
  .c/.h/.cpp/.y/.l). Untracked build artifacts (bison/flex/py outputs:
  cgraph/scan.c, cgraph/grammar.[ch], expr/exparse.[ch], common/htmlparse.[ch],
  common/colortbl.h, common/entities.h) are NOT sources. Their tracked
  generators that ARE in EXTS stand in as nodes (scan.l, grammar.y,
  exparse.y, htmlparse.y); the tracked **.py generators
  (common/make_colortbl.py, common/entities.py) are out-of-graph by EXTS**
  — provenance recorded here, no node (round-2 skeptic wording fix). If
  root is not a git repo, falls back to all matching files with a warning.
- Graphviz includes in-repo headers in ALL of these directive forms:
    #include "config.h"          quoted, step 1: relative to the includer
    #include <dotgen/dot.h>      angle with lib-dir prefix, step 2: relative
                                 to root (the -I path is the tree itself)
    #include "render.h"          quoted/bare, step 3: basename search across
                                 root/*/<basename> — how "render.h" in
                                 neatogen/ reaches common/render.h (the
                                 build's -I$(top_srcdir)/lib/common)
    #include <graphviz/cgraph.h> installed-name form: same basename search
  Step 3 applies to BOTH quote styles (documented per skeptic review: the
  written contract originally omitted the quoted fall-through). A name that
  resolves to no tracked file (config.h, math.h, windows.h, cairo...) is a
  system/third-party include: neither edge nor miss.
- Preprocessor conditionals: includes in BOTH arms of #ifdef/#else are
  counted (conservative over-approximation — more edges, never fewer; the
  starter's policy, extended to all conditional forms). Verified live case:
  dotgen/dotsplines.c's #ifdef ORTHO include is real (configure default ON).
- Ambiguous basenames (>1 tracked file): resolution picks sorted-first,
  logged to ambiguous.txt. This matches NO build's -I order by design; the
  exhaustive skeptic grep found zero bare includes of any ambiguous basename
  in the tree, so the tie-break is never consulted (documented limitation,
  not a correctness claim).
- The directive regex allows zero whitespace after the keyword
  (`#include<...>`, round-2 skeptic finding: rbtree/test_red_black_tree.c:7
  is the tree's only no-space site).
- Package-level condensation: edges and SCCs re-computed with each file
  mapped to its first path component (the C lib dir == planned Rust engine
  module), because the file graph being clean does not mean the module
  partition the compiler enforces is.

Output (same contract as the starter, plus pkg_* and ambiguous.txt):
  edges.tsv       "from\tto", one edge per line, in-repo only, sorted
  order.txt       migration order: one batch per line, dependencies first
                  (each line = one strongly connected component)
  cycles.txt      SCCs > 1 file
  pkg_edges.tsv   same edges, condensed to packages
  pkg_order.txt   package-level order
  pkg_cycles.txt  package-level SCCs > 1
  ambiguous.txt   basenames that matched >1 tracked file (resolution picked
                  sorted-first; never consulted on any live include)

Usage:
  python3 migration/depmap_c.py --root ~/src.svg/graphviz-16.1.0/lib \
      --out migration/depmap
"""

import argparse
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

EXTS = {".c", ".h", ".cpp", ".y", ".l"}
INCLUDE_RE = re.compile(r'^\s*#\s*include\s*[<"]([^">]+)[">]', re.MULTILINE)
SKIP_DIRS = {".git", "build", "vendor", "third_party", "node_modules",
             ".deps", ".libs"}
# installed-name form <graphviz/x.h>: strip this prefix, then search by basename
INSTALLED_PREFIX = "graphviz/"


def find_files(root: Path):
    candidates = [
        p for p in root.rglob("*")
        if p.suffix in EXTS
        and not any(part in SKIP_DIRS or part.startswith(".") for part in p.relative_to(root).parts)
    ]
    # tracked files only — build artifacts (bison/flex/py outputs) are not
    # sources; the generators (.y/.l, tracked) stand in their place
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "."],
            check=True, capture_output=True, text=True).stdout.splitlines()
        tracked = {Path(t).as_posix() for t in out}
        return sorted(p for p in candidates if p.relative_to(root).as_posix() in tracked)
    except (subprocess.CalledProcessError, FileNotFoundError):
        print("WARN: root is not a git repo — untracked build artifacts "
              "included as sources", file=sys.stderr)
        return sorted(candidates)


def extract_edges(files, root):
    rel = {p: p.relative_to(root).as_posix() for p in files}
    by_rel = {v: k for k, v in rel.items()}
    # basename -> sorted list of relpaths (for bare/installed-name search)
    by_base = defaultdict(list)
    for r in rel.values():
        by_base[Path(r).name].append(r)
    for v in by_base.values():
        v.sort()
    ambiguous = {b: v for b, v in sorted(by_base.items()) if len(v) > 1}

    def resolve(inc, includer):
        # 1. relative to the including file (quoted-include convention)
        cand = (includer.parent / inc).resolve()
        try:
            cand_rel = cand.relative_to(root).as_posix()
        except ValueError:
            cand_rel = None
        if cand_rel and cand_rel in by_rel:
            return cand_rel, False
        # 2. relative to root (the -I path is the tree itself)
        cand_rel = Path(inc).as_posix()
        if cand_rel in by_rel:
            return cand_rel, False
        # 3. basename search (bare <render.h>, <graphviz/cgraph.h>)
        base = inc
        if base.startswith(INSTALLED_PREFIX):
            base = base[len(INSTALLED_PREFIX):]
        if "/" not in base and base in by_base:
            return by_base[base][0], len(by_base[base]) > 1
        return None, False  # system / third-party: neither edge nor miss

    edges = set()
    used_ambiguous = set()
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        for inc in INCLUDE_RE.findall(text):
            target, was_ambiguous = resolve(inc, path)
            if target is None:
                continue
            if was_ambiguous:
                used_ambiguous.add(Path(target).name)
            if target != rel[path]:
                edges.add((rel[path], target))
        # implementation -> own header
        if path.suffix == ".c":
            hdr = path.with_suffix(".h")
            if hdr in rel and rel[hdr] != rel[path]:
                edges.add((rel[path], rel[hdr]))
    return sorted(edges), sorted(rel.values()), ambiguous, used_ambiguous


def tarjan_scc(nodes, edges):
    adj = {n: [] for n in nodes}
    for a, b in edges:
        adj[a].append(b)
    for n in adj:
        adj[n].sort()
    counter = [0]
    stack, on_stack = [], set()
    index, low = {}, {}
    sccs = []
    for start in nodes:
        if start in index:
            continue
        work = [(start, 0)]
        while work:
            node, pi = work[-1]
            if pi == 0:
                index[node] = low[node] = counter[0]
                counter[0] += 1
                stack.append(node)
                on_stack.add(node)
            recurse = False
            for i in range(pi, len(adj[node])):
                succ = adj[node][i]
                if succ not in index:
                    work[-1] = (node, i + 1)
                    work.append((succ, 0))
                    recurse = True
                    break
                elif succ in on_stack:
                    low[node] = min(low[node], index[succ])
            if recurse:
                continue
            if low[node] == index[node]:
                scc = []
                while True:
                    w = stack.pop()
                    on_stack.discard(w)
                    scc.append(w)
                    if w == node:
                        break
                sccs.append(sorted(scc))
            work.pop()
            if work:
                parent = work[-1][0]
                low[parent] = min(low[parent], low[node])
    return sccs


def condense_to_packages(nodes, edges):
    pkg_of = {n: n.split("/")[0] for n in nodes}
    pkgs = sorted(set(pkg_of.values()))
    pkg_edges = sorted({(pkg_of[a], pkg_of[b]) for a, b in edges if pkg_of[a] != pkg_of[b]})
    return pkgs, pkg_edges


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    args = ap.parse_args()
    root = args.root.resolve()
    files = find_files(root)
    edges, nodes, ambiguous, used_ambiguous = extract_edges(files, root)
    sccs = tarjan_scc(nodes, edges)
    cycles = [s for s in sccs if len(s) > 1]

    pkgs, pkg_edges = condense_to_packages(nodes, edges)
    pkg_sccs = tarjan_scc(pkgs, pkg_edges)
    pkg_cycles = [s for s in pkg_sccs if len(s) > 1]

    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "edges.tsv").write_text("from\tto\n" + "".join(f"{a}\t{b}\n" for a, b in edges))
    (args.out / "order.txt").write_text(
        "# migration order: one batch per line, dependencies first\n"
        + "".join("\t".join(s) + "\n" for s in sccs))
    (args.out / "cycles.txt").write_text(
        f"# strongly connected components > 1 file: {len(cycles)}\n"
        + "".join("\t".join(s) + "\n" for s in cycles))
    (args.out / "pkg_edges.tsv").write_text("from\tto\n" + "".join(f"{a}\t{b}\n" for a, b in pkg_edges))
    (args.out / "pkg_order.txt").write_text(
        "# package-level migration order: one batch per line, dependencies first\n"
        + "".join("\t".join(s) + "\n" for s in pkg_sccs))
    (args.out / "pkg_cycles.txt").write_text(
        f"# package-level strongly connected components > 1 package: {len(pkg_cycles)}\n"
        + "".join("\t".join(s) + "\n" for s in pkg_cycles))
    (args.out / "ambiguous.txt").write_text(
        "# basenames matching >1 in-repo file (sorted-first was picked)\n"
        + "".join(f"{b}\t" + "\t".join(v) + "\n" for b, v in ambiguous.items()))
    if used_ambiguous:
        (args.out / "ambiguous_used.txt").write_text(
            "# ambiguous basenames whose resolved edge the map actually contains\n"
            + "".join(f"{b}\t" + "\t".join(ambiguous[b]) + "\n"
                      for b in sorted(used_ambiguous)))
    print(f"files={len(files)} edges={len(edges)} batches={len(sccs)} "
          f"cycles={len(cycles)} packages={len(pkgs)} pkg_cycles={len(pkg_cycles)} "
          f"ambiguous_basenames={len(ambiguous)} ambiguous_used={len(used_ambiguous)}")
    if len(files) > 1 and not edges:
        print("WARN: 0 edges across multiple files — wrong --root or unresolvable "
              "includes", file=sys.stderr)


if __name__ == "__main__":
    main()
