#!/usr/bin/env python3
"""Generate the deterministic layout-oracle fixture corpus.

The script is the single source of truth for the normalized JSON graph
specs under tools/layout-oracle/fixtures.  Fixtures are intentionally small
and deterministic; each carries the equivalent reference source/options so
regenerating goldens does not need network access (given the pinned local
references or cached modules).
"""
from __future__ import annotations

import json
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures"

DEFAULT_W, DEFAULT_H = 72, 36


def node(nid, label=None, width=DEFAULT_W, height=DEFAULT_H, **attrs):
    d = {"id": nid, "width": width, "height": height}
    if label is not None:
        d["label"] = label
    if attrs:
        d["attrs"] = {str(k).replace("_", "-"): str(v) for k, v in attrs.items()}
    return d


def edge(tail, head, label=None, **attrs):
    d = {"tail": tail, "head": head}
    if label is not None:
        d["label"] = label
    if attrs:
        d["attrs"] = {str(k).replace("_", "-"): str(v) for k, v in attrs.items()}
    return d


def d2q(s):
    return '"' + str(s).replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def d2_ident(s):
    s = str(s)
    if s and (s[0].isalpha() or s[0] == '_') and all(c.isalnum() or c in '_-' for c in s):
        return s
    return d2q(s)


def d2_node(n, indent="", extra_attrs=None, port_lines=None):
    nid = n["id"]
    lines = []
    label = n.get("label")
    w, h = n.get("width"), n.get("height")
    attrs = dict(n.get("attrs") or {})
    if extra_attrs:
        attrs.update(extra_attrs)
    style = []
    if w is not None:
        style.append(f"width: {w}")
    if h is not None:
        style.append(f"height: {h}")
    # Formatting/option attrs that D2 understands directly.
    for k, v in attrs.items():
        if k in ("shape", "near", "direction", "labelposition"):
            style.append(f"{k}: {v}")
    if label is not None:
        head = f"{d2q(nid)}: {d2q(label)}"
    else:
        head = d2q(nid)
    if style or port_lines:
        lines.append(f"{indent}{head}: {{")
        for s in style:
            lines.append(f"{indent}  {s}")
        if port_lines:
            lines.extend(port_lines)
        lines.append(f"{indent}}}")
    else:
        lines.append(f"{indent}{head}")
    return "\n".join(lines)


def d2_edge(e):
    t, h = e["tail"], e["head"]
    lbl = e.get("label")
    if lbl is not None and lbl != "":
        return f"{d2q(t)} -> {d2q(h)}: {d2q(lbl)}"
    return f"{d2q(t)} -> {d2q(h)}"


def make_graph(nodes, edges, attrs=None, name="G"):
    return {
        "name": name,
        "directed": True,
        "attrs": {str(k): str(v) for k, v in (attrs or {}).items()},
        "nodes": nodes,
        "edges": edges,
    }


def emit(fx):
    fx["schema"] = 1
    path = FIXTURES / f"{fx['id']}.json"
    with path.open("w", encoding="utf-8") as f:
        json.dump(fx, f, indent=2, sort_keys=False)
        f.write("\n")


def add_fixture(fid, family, engine, description, nodes, edges, graph_attrs=None,
                oracle_extra=None, d2_source=None, oracle_tool=None,
                tolerances=None, acyclic=None, orthogonal=None):
    fx = {
        "id": fid,
        "family": family,
        "engine": engine,
        "description": description,
        "graph": make_graph(nodes, edges, graph_attrs),
        "oracle": oracle_extra or {},
    }
    if d2_source is not None:
        fx["oracle"].setdefault("tool", "d2-go-harness")
        fx["oracle"].setdefault("version", "3c8f51c680eb46ef77df3c001bdef6d8070c4fb7")
        fx["oracle"]["layout"] = "tala"
        fx["oracle"]["d2_source"] = d2_source
    if oracle_tool is not None:
        fx["oracle"].setdefault("tool", oracle_tool)
    if tolerances:
        fx["tolerances"] = tolerances
    if acyclic is not None:
        fx["acyclic"] = acyclic
    if orthogonal is not None:
        fx["orthogonal"] = orthogonal
    emit(fx)


def d2_plain_source(nodes, edges, direction=None, extras=None):
    out = []
    if direction:
        out.append(f"direction: {direction}")
    for line in extras or []:
        out.append(line)
    out.append("vars: {d2-config: {layout-engine: tala}}")
    for n in nodes:
        out.append(d2_node(n))
    for e in edges:
        out.append(d2_edge(e))
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------- TALA
TALA_DEFS = [
    ("chain", "down", ["a", "b", "c"], [("a", "b", None), ("b", "c", None)], {}),
    ("diamond", "down", ["a", "b", "c", "d"], [("a", "b", None), ("a", "c", None), ("b", "d", None), ("c", "d", None)], {}),
    ("right_branch", "right", ["a", "b", "c", "d"], [("a", "b", None), ("a", "c", None), ("b", "d", None), ("c", "d", None)], {}),
    ("fork_skip", "down", ["a", "b", "c", "d"], [("a", "b", None), ("a", "c", None), ("b", "d", None), ("c", "d", None), ("a", "d", None)], {}),
    ("fanout", "up", ["a", "b", "c", "d", "e"], [("a", "b", None), ("a", "c", None), ("a", "d", None), ("a", "e", None)], {}),
    ("cycle", "right", ["a", "b", "c"], [("a", "b", None), ("b", "c", None), ("c", "a", None)], {"acyclic": False}),
    ("tree", "down", ["r", "a", "b", "c", "d", "e", "f"], [("r", "a", None), ("r", "b", None), ("a", "c", None), ("a", "d", None), ("b", "e", None), ("b", "f", None)], {}),
    ("mesh", "down", ["a", "b", "c", "d", "e", "f"], [("a", "b", None), ("b", "c", None), ("a", "d", None), ("b", "e", None), ("c", "f", None), ("d", "e", None), ("e", "f", None)], {}),
    ("labels", "right", ["a", "b", "c", "d"], [("a", "b", "request"), ("a", "c", "cache"), ("b", "d", "commit"), ("c", "d", "reply")], {}),
    ("sizes", "down", ["hub", "x", "y", "z"], [("hub", "x", None), ("hub", "y", None), ("hub", "z", None)], {"large": True}),
]
for i, (name, direction, nids, edges0, extra) in enumerate(TALA_DEFS, 1):
    nodes = []
    for nid in nids:
        w, h = DEFAULT_W, DEFAULT_H
        if extra.get("large") and nid == "hub":
            w, h = 108, 54
        nodes.append(node(nid, width=w, height=h))
    edges = [edge(t, h, lbl) for (t, h, lbl) in edges0]
    gattrs = {"tala-seeds": "1", "direction": direction}
    fid = f"tala_{i:02d}_{name}"
    add_fixture(fid, "tala", "tala", f"TALA {name} graph, direction={direction}",
                nodes, edges, gattrs, d2_source=d2_plain_source(nodes, edges, direction),
                acyclic=extra.get("acyclic", True))

# ------------------------------------------------------------ ELK layered
ELK_L_DEFS = [
    ("chain", "DOWN", "ORTHOGONAL", ["a", "b", "c"], [("a", "b"), ("b", "c")], {}),
    ("diamond_right", "RIGHT", "ORTHOGONAL", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")], {"acyclic": True}),
    ("fanout_left", "LEFT", "POLYLINE", ["a", "b", "c", "d", "e"], [("a", "b"), ("a", "c"), ("a", "d"), ("a", "e")], {"acyclic": True}),
    ("tree_up", "UP", "SPLINES", ["r", "a", "b", "c", "d", "e", "f"], [("r", "a"), ("r", "b"), ("a", "c"), ("a", "d"), ("b", "e"), ("b", "f")], {"acyclic": True}),
    ("cycle", "DOWN", "ORTHOGONAL", ["a", "b", "c"], [("a", "b"), ("b", "c"), ("c", "a")], {"acyclic": False}),
    ("rankskip", "RIGHT", "ORTHOGONAL", ["a", "b", "c", "d"], [("a", "b"), ("b", "c"), ("c", "d"), ("a", "d")], {"acyclic": True}),
    ("parallel", "DOWN", "ORTHOGONAL", ["a", "b"], [("a", "b"), ("a", "b")], {"acyclic": True, "parallel": True}),
    ("spacing", "DOWN", "ORTHOGONAL", ["a", "b", "c", "d"], [("a", "c"), ("b", "c"), ("c", "d")], {"acyclic": True, "opts": {"elk.spacing.nodeNode": 35, "elk.layered.spacing.nodeNodeBetweenLayers": 48, "elk.spacing.edgeNode": 20}}),
    ("labels", "RIGHT", "POLYLINE", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")], {"acyclic": True, "labels": ["send", "cache", "commit", "ack"]}),
    ("mesh", "DOWN", "ORTHOGONAL", ["a", "b", "c", "d", "e", "f"], [("a", "b"), ("b", "c"), ("a", "d"), ("b", "e"), ("c", "f"), ("d", "e"), ("e", "f")], {"acyclic": True}),
]
for i, (name, direction, routing, nids, e0, extra) in enumerate(ELK_L_DEFS, 1):
    nodes = [node(n) for n in nids]
    opts = {"elk.algorithm": "layered", "elk.direction": direction, "elk.edgeRouting": routing, "elk.spacing.nodeNode": 20, "elk.layered.spacing.nodeNodeBetweenLayers": 20}
    opts.update(extra.get("opts", {}))
    labels = extra.get("labels")
    edges = [edge(t, h, labels[j] if labels else None) for j, (t, h) in enumerate(e0)]
    gattrs = {"elk.direction": direction, "elk.edgeRouting": routing}
    for k, v in extra.get("opts", {}).items():
        gattrs[k] = str(v)
    fid = f"elk_layered_{i:02d}_{name}"
    add_fixture(fid, "elk-layered", "elk-layered", f"ELK layered {name} ({direction}/{routing})",
                nodes, edges, gattrs,
                oracle_extra={"tool": "elkjs", "version": "0.12.0", "options": opts},
                acyclic=extra.get("acyclic", False))

# ------------------------------------------------------- ELK force/stress
def elk_graph_family(family, engine, algorithm, defs):
    for i, (name, nids, e0) in enumerate(defs, 1):
        nodes = [node(n) for n in nids]
        edges = [edge(t, h) for (t, h) in e0]
        opts = {"elk.algorithm": algorithm}
        fid = f"{family}_{i:02d}_{name}"
        add_fixture(fid, family, engine, f"ELK {algorithm} {name}", nodes, edges, {},
                    oracle_extra={"tool": "elkjs", "version": "0.12.0", "options": opts},
                    acyclic=False)

ELK_FORCE_DEFS = [
    ("chain", ["a", "b", "c"], [("a", "b"), ("b", "c")]),
    ("triangle", ["a", "b", "c"], [("a", "b"), ("b", "c"), ("c", "a")]),
    ("diamond", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")]),
    ("fanout", ["a", "b", "c", "d", "e"], [("a", "b"), ("a", "c"), ("a", "d"), ("a", "e")]),
    ("star6", ["c", "a", "b", "d", "e", "f"], [("c", "a"), ("c", "b"), ("c", "d"), ("c", "e"), ("c", "f")]),
    ("tree7", ["r", "a", "b", "c", "d", "e", "f"], [("r", "a"), ("r", "b"), ("a", "c"), ("a", "d"), ("b", "e"), ("b", "f")]),
    ("mesh", ["a", "b", "c", "d", "e", "f"], [("a", "b"), ("b", "c"), ("a", "d"), ("b", "e"), ("c", "f"), ("d", "e"), ("e", "f")]),
    ("ring5", ["a", "b", "c", "d", "e"], [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e"), ("e", "a")]),
    ("bipartite", ["a", "b", "c", "x", "y", "z"], [("a", "x"), ("a", "y"), ("b", "y"), ("b", "z"), ("c", "x"), ("c", "z")]),
    ("pairs", ["a", "b", "c", "d", "e", "f"], [("a", "b"), ("c", "d"), ("e", "f"), ("a", "c")]),
]
ELK_STRESS_DEFS = [
    ("chain", ["a", "b", "c"], [("a", "b"), ("b", "c")]),
    ("triangle", ["a", "b", "c"], [("a", "b"), ("b", "c"), ("c", "a")]),
    ("diamond", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")]),
    ("star5", ["c", "a", "b", "d", "e"], [("c", "a"), ("c", "b"), ("c", "d"), ("c", "e")]),
    ("tree6", ["r", "a", "b", "c", "d", "e"], [("r", "a"), ("r", "b"), ("a", "c"), ("a", "d"), ("b", "e")]),
    ("grid4", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")]),
    ("mesh5", ["a", "b", "c", "d", "e"], [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e"), ("e", "a"), ("a", "c")]),
    ("ring4", ["a", "b", "c", "d"], [("a", "b"), ("b", "c"), ("c", "d"), ("d", "a")]),
    ("pairs", ["a", "b", "c", "d", "e", "f"], [("a", "b"), ("c", "d"), ("e", "f"), ("b", "c")]),
    ("ladder", ["a", "b", "c", "d", "e", "f"], [("a", "b"), ("c", "d"), ("e", "f"), ("a", "c"), ("b", "d"), ("c", "e"), ("d", "f")]),
]
elk_graph_family("elk-force", "elk-force", "force", ELK_FORCE_DEFS)
elk_graph_family("elk-stress", "elk-stress", "stress", ELK_STRESS_DEFS)

# ------------------------------------------------------------ ELK packing
PACK_DEFS = [
    ("box6", "elk-box", "box", ["a", "b", "c", "d", "e", "f"], [], {}),
    ("box4_edges", "elk-box", "box", ["a", "b", "c", "d"], [("a", "b"), ("b", "c")], {}),
    ("box_sizes", "elk-box", "box", ["a", "b", "c", "d", "e"], [], {"sizes": [1, 2, 3, 4, 5]}),
    ("fixed_pair", "elk-fixed", "fixed", ["a", "b", "c"], [], {"pos": [[72, 72], [180, 108], [288, 72]]}),
    ("fixed_grid", "elk-fixed", "fixed", ["a", "b", "c", "d"], [], {"pos": [[72, 72], [180, 72], [72, 144], [180, 144]]}),
    ("random_seed1", "elk-random", "random", ["a", "b", "c", "d", "e"], [("a", "b")], {"seed": 1}),
    ("random_seed7", "elk-random", "random", ["a", "b", "c", "d", "e"], [("a", "b")], {"seed": 7}),
    ("spore_overlap", "elk-spore-overlap", "sporeOverlap", ["a", "b", "c", "d", "e"], [], {}),
    ("spore_compaction", "elk-spore-compaction", "sporeCompaction", ["a", "b", "c", "d", "e", "f"], [], {}),
    ("rect_packing", "elk-rectangle-packing", "rectpacking", ["a", "b", "c", "d", "e", "f"], [], {"sizes": [1, 2, 3, 2, 1, 4]}),
]
for i, (name, engine, alg, nids, e0, extra) in enumerate(PACK_DEFS, 1):
    nodes = []
    sizes = extra.get("sizes", [1] * len(nids))
    pos = extra.get("pos", [None] * len(nids))
    for j, nid in enumerate(nids):
        scale = sizes[j]
        w, h = DEFAULT_W + (scale - 1) * 18, DEFAULT_H + (scale - 1) * 10
        attrs = {}
        if pos[j] is not None:
            attrs["pos"] = f"{pos[j][0]},{pos[j][1]}"
            attrs["pin"] = "true"
        nodes.append(node(nid, width=w, height=h, **attrs))
    edges = [edge(t, h) for (t, h) in e0]
    opts = {"elk.algorithm": alg}
    gattrs = {}
    if extra.get("seed"):
        opts["elk.randomSeed"] = extra["seed"]
        gattrs["elk.randomSeed"] = str(extra["seed"])
    fid = f"elk_packing_{i:02d}_{name}"
    add_fixture(fid, "elk-packing", engine, f"ELK packing {name} ({engine})", nodes, edges, gattrs,
                oracle_extra={"tool": "elkjs", "version": "0.12.0", "options": opts}, acyclic=False)

# --------------------------------------------------------------- dagre
DAGRE_DEFS = [
    ("chain_tb", ["a", "b", "c"], [("a", "b"), ("b", "c")], {"rankdir": "TB"}, {"rankdir": "TB"}),
    ("diamond_lr", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")], {"rankdir": "LR"}, {"rankdir": "LR"}),
    ("fanout_bt", ["a", "b", "c", "d", "e"], [("a", "b"), ("a", "c"), ("a", "d"), ("a", "e")], {"rankdir": "BT"}, {"rankdir": "BT"}),
    ("tree_rl", ["r", "a", "b", "c", "d", "e", "f"], [("r", "a"), ("r", "b"), ("a", "c"), ("a", "d"), ("b", "e"), ("b", "f")], {"rankdir": "RL"}, {"rankdir": "RL"}),
    ("cycle_tb", ["a", "b", "c"], [("a", "b"), ("b", "c"), ("c", "a")], {"rankdir": "TB"}, {"rankdir": "TB"}, False),
    ("parallel_lr", ["a", "b"], [("a", "b"), ("a", "b")], {"rankdir": "LR"}, {"rankdir": "LR"}),
    ("labels_tb", ["a", "b", "c", "d"], [("a", "b", "one"), ("a", "c", "two"), ("b", "d", "three"), ("c", "d", "four")], {"rankdir": "TB"}, {"rankdir": "TB"}),
    ("spacing_custom", ["a", "b", "c", "d"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")], {"rankdir": "TB", "nodesep": "25", "ranksep": "40", "edgesep": "12", "marginx": "10", "marginy": "15"}, {"rankdir": "TB", "nodesep": 25, "ranksep": 40, "edgesep": 12, "marginx": 10, "marginy": 15}),
    ("ranker", ["a", "b", "c", "d", "e"], [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d"), ("d", "e")], {"rankdir": "TB", "ranker": "longest-path", "acyclicer": "greedy"}, {"rankdir": "TB", "ranker": "longest-path", "acyclicer": "greedy"}),
    ("skip_tb", ["a", "b", "c", "d"], [("a", "b"), ("b", "c"), ("c", "d"), ("a", "d")], {"rankdir": "TB"}, {"rankdir": "TB"}),
]
for i, item in enumerate(DAGRE_DEFS, 1):
    name, nids, e0, gattrs, opts = item[:5]
    acyc = item[5] if len(item) > 5 else True
    nodes = [node(n) for n in nids]
    edges = []
    for j, ent in enumerate(e0):
        if len(ent) == 3:
            t, h, lbl = ent
        else:
            t, h = ent
            lbl = None
        edges.append(edge(t, h, lbl))
    fid = f"dagre_{i:02d}_{name}"
    add_fixture(fid, "dagre", "dagre", f"dagre {name} rankdir={gattrs['rankdir']}", nodes, edges, gattrs,
                oracle_extra={"tool": "dagre", "version": "3.1.1", "options": opts}, acyclic=acyc)

# ------------------------------------------------------------- d2 grid
GRID_DEFS = [
    ("1x2", 1, 2, [("a", "b")]),
    ("2x1", 2, 1, [("a", "b")]),
    ("2x2", 2, 2, [("a", "b"), ("b", "d")]),
    ("2x3", 2, 3, [("a", "b"), ("c", "e"), ("b", "f")]),
    ("3x2", 3, 2, [("a", "c"), ("b", "d"), ("e", "f")]),
    ("3x3_edges", 3, 3, [("a", "b"), ("b", "c"), ("d", "e"), ("e", "f"), ("g", "h"), ("h", "i")]),
    ("2x2_labels", 2, 2, [("a", "b", "next"), ("c", "d", "next")]),
    ("1x4_chain", 1, 4, [("a", "b"), ("b", "c"), ("c", "d")]),
    ("2x2_sizes", 2, 2, [("a", "d")]),
    ("3x2_diag", 3, 2, [("a", "d"), ("c", "f"), ("d", "f")]),
]
for i, (name, rows, cols, e0) in enumerate(GRID_DEFS, 1):
    nids = [chr(ord('a') + k) for k in range(rows * cols)]
    nodes = []
    for j, nid in enumerate(nids):
        w, h = DEFAULT_W, DEFAULT_H
        if name == "2x2_sizes" and j == 0:
            w, h = 108, 54
        nodes.append(node(nid, width=w, height=h))
    edges = []
    for ent in e0:
        t, h = ent[0], ent[1]
        lbl = ent[2] if len(ent) > 2 else None
        edges.append(edge(t, h, lbl))
    gattrs = {"grid-rows": str(rows), "grid-columns": str(cols)}
    src = [f"grid-rows: {rows}", f"grid-columns: {cols}", "vars: {d2-config: {layout-engine: tala}}"]
    src += [d2_node(n) for n in nodes]
    src += [d2_edge(e) for e in edges]
    def cell(nid):
        idx = nids.index(nid)
        return idx // cols, idx % cols
    ortho = all(cell(e["tail"])[0] == cell(e["head"])[0] or cell(e["tail"])[1] == cell(e["head"])[1] for e in edges)
    fid = f"d2_grid_{i:02d}_{name}"
    add_fixture(fid, "d2-grid", "grid", f"d2grid {rows}x{cols} {name}", nodes, edges, gattrs,
                d2_source="\n".join(src) + "\n", acyclic=True, orthogonal=ortho)

# --------------------------------------------------------- d2 sequence2
SEQ_DEFS = [
    ("two_sync", ["a", "b"], [("a", "b", "hello")]),
    ("roundtrip", ["a", "b"], [("a", "b", "request"), ("b", "a", "response")]),
    ("self_call", ["a", "b"], [("a", "b", "call"), ("b", "b", "work"), ("b", "a", "done")]),
    ("three_actors", ["a", "b", "c"], [("a", "b", "one"), ("b", "c", "two"), ("c", "a", "three")]),
    ("four_actors", ["a", "b", "c", "d"], [("a", "b", "m1"), ("b", "c", "m2"), ("c", "d", "m3"), ("d", "a", "m4")]),
    ("async_pair", ["a", "b"], [("a", "b", "async"), ("b", "a", "reply")]),
    ("fan_messages", ["a", "b", "c", "d"], [("a", "b", "x"), ("a", "c", "y"), ("a", "d", "z")]),
    ("captions", ["a", "b", "c"], [("a", "b", "above"), ("b", "c", "below"), ("c", "a", "center")]),
    ("long_labels", ["a", "b", "c"], [("a", "b", "a longer request label"), ("b", "c", "another response"), ("c", "a", "final")]),
    ("interleaved", ["a", "b", "c"], [("a", "c", "skip"), ("b", "c", "to-c"), ("a", "b", "to-b"), ("c", "b", "back")]),
]
for i, (name, actors, msgs) in enumerate(SEQ_DEFS, 1):
    nodes = [node(a, width=72, height=36) for a in actors]
    edges = []
    for j, (t, h, lbl) in enumerate(msgs):
        attrs = {}
        if name == "async_pair" and j == 0:
            attrs["sequence-kind"] = "async"
            attrs["sequence-drop"] = "90"
        if name == "captions":
            attrs["sequence-caption-position"] = ["above", "below", "center"][j]
        if name == "self_call" and t == h:
            attrs["sequence-kind"] = "self"
        edges.append(edge(t, h, lbl, **attrs))
    src = ["layout: sequence", "vars: {d2-config: {layout-engine: tala}}"]
    for nid in actors:
        src.append(d2_node(node(nid)))
    for e in edges:
        src.append(d2_edge(e))
    fid = f"d2_sequence2_{i:02d}_{name}"
    add_fixture(fid, "d2-sequence2", "sequence2", f"d2 sequence2 {name}", nodes, edges, {},
                d2_source="\n".join(src) + "\n", acyclic=None, orthogonal=False)

# ------------------------------------------------------------- d2 ports
PORTS_DEFS = [
    ("single_right", [("a", {"ports": "p:right"}), ("b", {})], [("a:p", "b", None)]),
    ("single_left", [("a", {"ports": "p:left"}), ("b", {})], [("a:p", "b", None)]),
    ("single_top", [("a", {"ports": "p:top"}), ("b", {})], [("a:p", "b", None)]),
    ("two_sides", [("a", {"ports": "p0:left p1:right"}), ("b", {})], [("a:p0", "b", None), ("a:p1", "b", None)]),
    ("fan_bottom", [("a", {"ports": "p:bottom"}), ("b", {}), ("c", {}), ("d", {})], [("a:p", "b", None), ("a:p", "c", None), ("a:p", "d", None)]),
    ("incoming_top", [("a", {"ports": "p:top"}), ("b", {})], [("b", "a:p", None)]),
    ("two_hosts", [("a", {"ports": "out:right"}), ("b", {"ports": "in:left"})], [("a:out", "b:in", None)]),
    ("labels_port", [("a", {"ports": "p:right"}), ("b", {})], [("a:p", "b", "msg")]),
    ("obstacle", [("a", {"ports": "out:right"}), ("b", {}), ("c", {})], [("a", "c", None), ("c", "b", None), ("a:out", "b", None)]),
    ("four_ports", [("a", {"ports": "l:left r:right t:top d:bottom"}), ("b", {}), ("c", {}), ("d", {}), ("e", {})], [("a:l", "b", None), ("a:r", "c", None), ("a:t", "d", None), ("a:d", "e", None)]),
]
for i, (name, node_defs, e0) in enumerate(PORTS_DEFS, 1):
    nodes = []
    for nid, extra in node_defs:
        nodes.append(node(nid, **{k: v for k, v in extra.items()}))
    edges = []
    for t, h, lbl in e0:
        edges.append(edge(t, h, lbl))
    src = ["direction: down", "vars: {d2-config: {layout-engine: tala}}"]
    for n in nodes:
        ports = (n.get("attrs") or {}).get("ports")
        if ports:
            port_lines = []
            for tok in ports.split():
                parts = tok.split(":")
                pname, side = parts[0], parts[1] if len(parts) > 1 else "auto"
                if side == "auto":
                    port_lines.append(f"  {d2_ident(pname)}: {{shape: port}}")
                else:
                    port_lines.append(f"  {d2_ident(pname)}: {{shape: port {{side: {side}}}}}")
            src.append(d2_node(n, port_lines=port_lines))
        else:
            src.append(d2_node(n))
    def ref(raw):
        if ":" in raw:
            node_id, port_id = raw.split(":", 1)
            return f"{d2_ident(node_id)}.{d2_ident(port_id)}"
        return d2_ident(raw)
    for e in edges:
        t = ref(e["tail"])
        h = ref(e["head"])
        lbl = e.get("label")
        if lbl:
            src.append(f"{t} -> {h}: {d2q(lbl)}")
        else:
            src.append(f"{t} -> {h}")
    fid = f"d2_ports_{i:02d}_{name}"
    add_fixture(fid, "d2-ports", "d2-ports", f"d2ports {name}", nodes, edges, {},
                d2_source="\n".join(src) + "\n", acyclic=True, orthogonal=True)

# --------------------------------------------------------------- near
NEAR_DEFS = [
    ("top_center", ["top-center"], [("a", {}), ("b", {})], [("a", "b")]),
    ("top_left", ["top-left"], [("a", {}), ("b", {})], [("a", "b")]),
    ("top_right", ["top-right"], [("a", {}), ("b", {})], [("a", "b")]),
    ("center_left", ["center-left"], [("a", {}), ("b", {})], [("a", "b")]),
    ("center_right", ["center-right"], [("a", {}), ("b", {})], [("a", "b")]),
    ("bottom_left", ["bottom-left"], [("a", {}), ("b", {})], [("a", "b")]),
    ("bottom_center", ["bottom-center"], [("a", {}), ("b", {})], [("a", "b")]),
    ("bottom_right", ["bottom-right"], [("a", {}), ("b", {})], [("a", "b")]),
    ("pair_corners", ["top-left", "bottom-right"], [("a", {}), ("b", {})], [("a", "b")]),
    ("title_and_note", ["top-center", "bottom-center"], [("a", {}), ("b", {}), ("c", {})], [("a", "b"), ("b", "c")]),
]
for i, (name, nears, base_nodes, e0) in enumerate(NEAR_DEFS, 1):
    nodes = []
    for nid, extra in base_nodes:
        nodes.append(node(nid, **extra))
    for j, pos in enumerate(nears):
        nid = "note" if len(nears) == 1 else ("title" if j == 0 else "footer")
        nodes.append(node(nid, **{"near": pos}))
    edges = [edge(t, h) for (t, h) in e0]
    src = ["vars: {d2-config: {layout-engine: tala}}"]
    for n in nodes:
        attrs = n.get("attrs") or {}
        if attrs.get("near"):
            src.append(f"{d2q(n['id'])}: {{near: {attrs['near']}; width: {n['width']}; height: {n['height']}}}")
        else:
            src.append(d2_node(n))
    for e in edges:
        src.append(d2_edge(e))
    fid = f"near_{i:02d}_{name}"
    add_fixture(fid, "near", "near", f"d2near {name}", nodes, edges, {},
                d2_source="\n".join(src) + "\n", acyclic=True, orthogonal=False)

if __name__ == "__main__":
    FIXTURES.mkdir(parents=True, exist_ok=True)
    print(f"fixtures in {FIXTURES}")
