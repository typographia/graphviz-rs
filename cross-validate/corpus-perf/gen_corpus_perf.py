#!/usr/bin/env python3
"""corpus-perf source generator — T9 Phase A (perf-brief 2026-09-30).

Emits the committed `cross-validate/corpus-perf/*.gv` sources byte-identically
on every run.  Determinism contract:

  * fixed seeds, hand-rolled xorshift64 (no python `random`, whose methods
    have drifted across CPython releases);
  * no clock, no entropy, no set/dict iteration order in the output path —
    lists only;
  * integer-only layout numbers; the only floats are C-side layout results.

Sizes are calibrated against the C reference (cross-validate/ref-root/bin/dot)
PINNED with `taskset -c 2,3` (the same condition perf_harness.sh measures
under) so every file lands in the brief's ~0.3-3 s reference window; the
per-file `ref:` comment is the single-probe time that drove the choice.

Known exclusion (measured, not guessed): `style=filled` on record/Mrecord
nodes is LEFT OUT of the mixed class — the port currently renders that node
body with `stroke="none"` where the reference emits `stroke="black"`
(minimal repro: `digraph{a[shape=Mrecord,style="filled",fillcolor=palegreen,
label="<p1> x|<p2> y"];}`, ref svg line for the node path).  Every other
style/shape/port combination exercised here is byte-exact against the
reference at these sizes.  Filling this gap is a Phase C candidate; do not
"fix" it by silently re-adding filled records.
"""

import argparse
import os
import sys


class Rng:
    """xorshift64* — enough for edge placement, stable forever."""

    __slots__ = ("s",)

    def __init__(self, seed):
        self.s = seed & 0xFFFFFFFFFFFFFFFF or 0x9E3779B97F4A7C15

    def next(self):
        s = self.s
        s ^= (s << 13) & 0xFFFFFFFFFFFFFFFF
        s ^= s >> 7
        s ^= (s << 17) & 0xFFFFFFFFFFFFFFFF
        self.s = s
        return s

    def below(self, n):
        return self.next() % n


# --------------------------------------------------------------- class: layered
# Layered DAG, forward edges only (rank=r network-simplex + mincross stress).
# ref pinned: s(20x100)=487ms m(30x100)=946ms l(32x120)≈1.35s
def layered(ranks, per_rank, seed):
    r = Rng(seed)
    out = ["digraph perf_layered {"]
    names = [[f"r{rank}n{i}" for i in range(per_rank)] for rank in range(ranks)]
    for rank in range(ranks):
        out.append("  {rank=same; " + "; ".join(names[rank]) + ";}")
    for rank in range(ranks - 1):
        for a in names[rank]:
            k = 1 + r.below(2)  # 1..2 forward edges
            for _ in range(k):
                out.append(f"  {a} -> {names[rank + 1][r.below(per_rank)]};")
            if r.below(10) == 0 and rank + 2 < ranks:  # 10% rank-skip edges
                out.append(f"  {a} -> {names[rank + 2][r.below(per_rank)]};")
    out.append("}")
    return "\n".join(out) + "\n"


# --------------------------------------------------------------- class: clusters
# Two-level clusters (sibling tops, nested leaves), intra-leaf chains plus
# random inter-leaf edges (collapse_sets / cluster rank aliasing).
# ref pinned: m(12x4x25)=327ms l(20x5x25)=1247ms
def clusters(n_top, kids, nodes_per_leaf, inter, seed):
    r = Rng(seed)
    out = ["digraph perf_clusters {"]
    for t in range(n_top):
        out.append(f"  subgraph cluster_t{t} {{")
        for k in range(kids):
            out.append(f"    subgraph cluster_t{t}k{k} {{")
            for i in range(nodes_per_leaf):
                out.append(f"      t{t}k{k}n{i};")
            out.append("    }")
        out.append("  }")
    edges = 0
    for t in range(n_top):  # intra-leaf chains
        for k in range(kids):
            ns = [f"t{t}k{k}n{i}" for i in range(nodes_per_leaf)]
            for i in range(len(ns) - 1):
                out.append(f"  {ns[i]} -> {ns[i + 1]};")
                edges += 1
    leaves_t = [r.below(n_top) for _ in range(inter)]
    leaves_k = [r.below(kids) for _ in range(inter)]
    for j in range(inter):  # inter-leaf edges (sibling + crossing clusters)
        t1, k1 = leaves_t[j], leaves_k[j]
        t2 = r.below(n_top)
        k2 = r.below(kids)
        out.append(
            f"  t{t1}k{k1}n{r.below(nodes_per_leaf)}"
            f" -> t{t2}k{k2}n{r.below(nodes_per_leaf)};"
        )
        edges += 1
    out.append("}")
    return "\n".join(out) + "\n"


# --------------------------------------------------------------- class: crossings
# Two ranks, dense random bipartite edges (mincross) + a flat chain inside the
# bottom rank (dotsplines flat-edge path).
# ref pinned: m(100@30%)=577ms l(120@28%)=950ms
def crossings(per_side, density_pct, seed):
    r = Rng(seed)
    out = ["digraph perf_crossings {"]
    a = [f"a{i}" for i in range(per_side)]
    b = [f"b{i}" for i in range(per_side)]
    out.append("  {rank=same; " + "; ".join(a) + ";}")
    out.append("  {rank=same; " + "; ".join(b) + ";}")
    for x in a:
        for y in b:
            if r.below(100) < density_pct:
                out.append(f"  {x} -> {y};")
    for i in range(per_side - 1):
        if r.below(2) == 0:
            out.append(f"  {b[i]} -> {b[i + 1]};")
    out.append("}")
    return "\n".join(out) + "\n"


# --------------------------------------------------------------- class: htmltables
# HTML-like table labels (parse/size/draw per cell) + port edges.
# ref pinned: m(2800@<=3x3)≈342ms
def htmltables(n_nodes, seed):
    r = Rng(seed)
    out = ["digraph perf_htmltables {"]
    out.append("  node [shape=plaintext];")
    ns = [f"h{i}" for i in range(n_nodes)]
    for i, n in enumerate(ns):
        rows = 1 + r.below(3)
        cols = 1 + r.below(3)
        t = ['<TABLE BORDER="0" CELLBORDER="1" CELLSPACING="0" CELLPADDING="4">']
        for rr in range(rows):
            t.append("<TR>")
            for cc in range(cols):
                t.append(f'<TD PORT="p{rr}{cc}">r{rr}c{cc} n{i}</TD>')
            t.append("</TR>")
        t.append("</TABLE>")
        out.append(f"  {n} [label=<{''.join(t)}>];")
    for i in range(n_nodes - 1):
        j = i + 1 + r.below(min(3, n_nodes - i - 1))
        out.append(f"  {ns[i]}:p00 -> {ns[j]}:p00;")
    out.append("}")
    return "\n".join(out) + "\n"


# --------------------------------------------------------------- class: wideflat
# One huge rank (rank=same) with a skip-chain of flat edges — position/x-track
# + flat-edge ordering at width.
# ref pinned: m(10000, skips 1,2,3 @60%)=312ms
def wideflat(n_nodes, seed):
    r = Rng(seed)
    out = ["digraph perf_wideflat {"]
    ns = [f"w{i}" for i in range(n_nodes)]
    out.append("  {rank=same; " + "; ".join(ns) + ";}")
    for i in range(n_nodes):
        for k in (1, 2, 3):
            if i + k < n_nodes and r.below(100) < 60:
                out.append(f"  {ns[i]} -> {ns[i + k]};")
    out.append("}")
    return "\n".join(out) + "\n"


# --------------------------------------------------------------- class: mixed
# record/Mrecord + ports + per-shape style mix + labelled/coloured edges
# (shapes + emit).  NOTE: no `style=filled` on record shapes — see module
# docstring; every other cell of this matrix is verified byte-exact.
# ref pinned: m(1800)≈540-670ms
def mixed(n_nodes, seed):
    r = Rng(seed)
    out = ["digraph perf_mixed {"]
    rec_shapes = ("record", "Mrecord")
    rec_styles = ("bold", "dashed", "rounded", "bold,dashed")
    plain_shapes = ("box", "ellipse", "plaintext")
    plain_styles = ("filled", "dashed", "bold", "rounded", "filled,rounded")
    colors = ("lightblue", "lightgray", "palegreen", "pink", "gold")
    ns = [f"m{i}" for i in range(n_nodes)]
    is_record = []
    for i, n in enumerate(ns):
        if r.below(2) == 0:
            sh = rec_shapes[r.below(2)]
            st = rec_styles[r.below(4)]
            is_record.append(True)
            out.append(
                f'  {n} [shape={sh}, style="{st}", '
                f'label="<p1> left {i} | <p2> mid {i} | <p3> right {i}"];'
            )
        else:
            sh = plain_shapes[r.below(3)]
            st = plain_styles[r.below(5)]
            col = colors[r.below(5)]
            is_record.append(False)
            out.append(
                f'  {n} [shape={sh}, style="{st}", fillcolor={col}, '
                f'label="node {i}"];'
            )
    for i in range(n_nodes - 1):
        span = min(4, n_nodes - i - 1)
        j = i + 1 + r.below(span)
        p1 = f":p{r.below(3) + 1}" if is_record[i] else ""
        p2 = f":p{r.below(3) + 1}" if is_record[j] else ""
        style = ("", ", style=dashed", ", style=bold")[r.below(3)]
        color = "" if r.below(4) else ", color=red"
        out.append(f'  {ns[i]}{p1} -> {ns[j]}{p2} [label="e{i}"{style}{color}];')
    out.append("}")
    return "\n".join(out) + "\n"


# ------------------------------------------------------------------- the corpus
# (stem, builder, seed) — sizes are the calibrated constants; the comment is
# the pinned single-probe reference time that justified the size.
CORPUS = [
    ("perf-layered-s", lambda s: layered(20, 100, s), 101),    # ref 487ms, 72KB
    ("perf-layered-m", lambda s: layered(30, 100, s), 102),    # ref 946ms, 112KB
    ("perf-layered-l", lambda s: layered(32, 120, s), 103),    # ref ~1.35s
    ("perf-clusters-m", lambda s: clusters(12, 4, 25, 300, s), 201),   # ref 327ms
    ("perf-clusters-l", lambda s: clusters(20, 5, 25, 625, s), 202),   # ref 1247ms
    ("perf-crossings-m", lambda s: crossings(100, 30, s), 301),        # ref 577ms
    ("perf-crossings-l", lambda s: crossings(120, 28, s), 302),        # ref 950ms
    ("perf-htmltables-m", lambda s: htmltables(2800, s), 401),         # ref ~342ms
    ("perf-wideflat-m", lambda s: wideflat(10000, s), 501),            # ref 312ms
    ("perf-mixed-m", lambda s: mixed(1800, s), 601),                   # ref ~600ms
    # The -xs tier (user directive 2026-10-18): ~10%-scale variants of the
    # classes whose circo reference runtime is multi-hour (block-cut
    # crossing minimization is superlinear).  Fixed seeds, deterministic
    # like every row; ADDITIVE — the full-size originals above are
    # untouched and remain the close bar for the other engines.
    ("perf-layered-xs", lambda s: layered(8, 60, s), 111),     # ~480 nodes
    ("perf-clusters-xs", lambda s: clusters(4, 3, 15, 60, s), 211),    # ~180 nodes
    ("perf-crossings-xs", lambda s: crossings(30, 10, s), 311),        # ~300 nodes
]


def generate(outdir):
    os.makedirs(outdir, exist_ok=True)
    written = []
    for stem, build, seed in CORPUS:
        path = os.path.join(outdir, stem + ".gv")
        with open(path, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(build(seed))
        written.append(stem + ".gv")
    return written


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", required=True, help="directory to write the .gv sources into")
    args = ap.parse_args()
    written = generate(args.out)
    print("\n".join(written))
    return 0


if __name__ == "__main__":
    sys.exit(main())
