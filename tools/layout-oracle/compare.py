#!/usr/bin/env python3
"""Structural + reference-golden comparison for the layout oracle corpus.

Reads normalized fixture specs, candidate layout JSON (graphviz-rs dump), and
checked-in reference goldens.  Structural constraints are strict for every
fixture; golden geometry differences must be within the fixture/family
tolerances or be listed explicitly in known-gaps.json with a recorded baseline.

Only the Python standard library is used so the CI gate needs no network.
"""
from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

DEFAULT_TOLERANCES = {
    "node_center": 0.5,
    "node_size": 0.5,
    "route": 2.0,
    "label": 2.0,
    "total_route_pct": 2.0,
}

GROUP_DEFAULTS = {
    "tala": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "elk-layered": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "elk-force": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "elk-stress": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "elk-packing": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "dagre": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "d2-grid": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "d2-sequence2": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "d2-ports": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
    "near": {"node_center": 0.5, "node_size": 0.5, "route": 2.0, "label": 2.0},
}


def load_json(path: Path):
    with path.open(encoding="utf-8") as f:
        return json.load(f)


def box_of(node):
    x = float(node.get("x", 0.0))
    y = float(node.get("y", 0.0))
    w = float(node.get("width", 0.0))
    h = float(node.get("height", 0.0))
    if "x0" in node and "x1" in node:
        x0, x1 = float(node["x0"]), float(node["x1"])
    else:
        x0, x1 = x - w / 2.0, x + w / 2.0
    if "y0" in node and "y1" in node:
        y0, y1 = float(node["y0"]), float(node["y1"])
    else:
        y0, y1 = y - h / 2.0, y + h / 2.0
    return {"x": x, "y": y, "w": w, "h": h, "x0": x0, "y0": y0, "x1": x1, "y1": y1}


def finite_num(v):
    return isinstance(v, (int, float)) and math.isfinite(float(v))


def boxes_overlap(a, b, margin=0.5):
    return (
        a["x0"] < b["x1"] - margin
        and b["x0"] < a["x1"] - margin
        and a["y0"] < b["y1"] - margin
        and b["y0"] < a["y1"] - margin
    )


def point_box_dist(p, b):
    x, y = p
    dx = max(b["x0"] - x, 0.0, x - b["x1"])
    dy = max(b["y0"] - y, 0.0, y - b["y1"])
    return math.hypot(dx, dy)


def point_box_depth(p, b):
    x, y = p
    if not (b["x0"] <= x <= b["x1"] and b["y0"] <= y <= b["y1"]):
        return 0.0
    return min(x - b["x0"], b["x1"] - x, y - b["y0"], b["y1"] - y)


def point_seg_dist(p, a, b):
    px, py = p
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    den = dx * dx + dy * dy
    if den <= 1e-18:
        return math.hypot(px - ax, py - ay)
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / den))
    qx, qy = ax + t * dx, ay + t * dy
    return math.hypot(px - qx, py - qy)


def point_polyline_dist(p, pts):
    if not pts:
        return float("inf")
    if len(pts) == 1:
        return math.hypot(p[0] - pts[0][0], p[1] - pts[0][1])
    return min(point_seg_dist(p, pts[i], pts[i + 1]) for i in range(len(pts) - 1))


def sample_polyline(pts, per_seg=4):
    if not pts:
        return []
    out = [pts[0]]
    for i in range(len(pts) - 1):
        a, b = pts[i], pts[i + 1]
        for k in range(1, per_seg + 1):
            t = k / per_seg
            out.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
    return out


def polyline_hausdorff(a, b):
    if not a or not b:
        return float("inf")
    sa = sample_polyline(a)
    sb = sample_polyline(b)
    d1 = max(point_polyline_dist(p, b) for p in sa)
    d2 = max(point_polyline_dist(p, a) for p in sb)
    return max(d1, d2)


def polyline_length(pts):
    total = 0.0
    for i in range(len(pts) - 1):
        total += math.hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1])
    return total


def normalize_endpoint(raw, node_ids):
    s = str(raw or "")
    best = None
    for nid in node_ids:
        if s == nid or s.startswith(nid + ":") or s.startswith(nid + "."):
            if best is None or len(nid) > len(best):
                best = nid
    if best is not None:
        return best
    return s.split(":", 1)[0].split(".", 1)[0]


def layout_edges_map(fixture_edges, layout_edges, node_ids):
    """Match fixture edges (canonical order) to emitted layout edges."""
    if len(layout_edges) != len(fixture_edges):
        return None, (
            f"edge count mismatch: fixture has {len(fixture_edges)}, layout has {len(layout_edges)}"
        )
    used = [False] * len(layout_edges)
    matched = []
    for i, fe in enumerate(fixture_edges):
        want = (
            normalize_endpoint(fe.get("tail", ""), node_ids),
            normalize_endpoint(fe.get("head", ""), node_ids),
        )
        found = None
        for j, le in enumerate(layout_edges):
            if used[j]:
                continue
            got = (
                normalize_endpoint(le.get("tail", ""), node_ids),
                normalize_endpoint(le.get("head", ""), node_ids),
            )
            if got == want:
                found = j
                break
        if found is None:
            return None, (
                f"edge {i} endpoint mismatch: fixture {want[0]}->{want[1]} not found in layout"
            )
        used[found] = True
        matched.append((fe, layout_edges[found], i))
    return matched, None


def route_of(edge):
    route = edge.get("route") or []
    out = []
    for p in route:
        if isinstance(p, dict):
            if finite_num(p.get("x")) and finite_num(p.get("y")):
                out.append((float(p["x"]), float(p["y"])))
        elif isinstance(p, (list, tuple)) and len(p) >= 2:
            if finite_num(p[0]) and finite_num(p[1]):
                out.append((float(p[0]), float(p[1])))
    return out


def graph_attr(fx, name):
    return (fx.get("graph", {}).get("attrs") or {}).get(name)


def orientation_of(fx):
    family = fx.get("family", "")
    if family in ("elk-force", "elk-stress", "elk-packing", "near", "d2-grid", "d2-ports", "d2-sequence2"):
        return None
    raw = graph_attr(fx, "direction")
    if raw:
        m = raw.strip().lower()
        return {"down": "down", "up": "up", "right": "right", "left": "left"}.get(m)
    raw = graph_attr(fx, "elk.direction")
    if raw:
        m = raw.strip().lower()
        return {"down": "down", "up": "up", "right": "right", "left": "left"}.get(m)
    raw = graph_attr(fx, "rankdir")
    if raw:
        m = raw.strip().upper()
        return {"TB": "down", "BT": "up", "LR": "right", "RL": "left"}.get(m)
    return None


def port_specs(fx):
    specs = {}
    for n in fx.get("graph", {}).get("nodes", []):
        ports = (n.get("attrs") or {}).get("ports")
        if not ports:
            continue
        for tok in ports.split():
            parts = tok.split(":")
            if len(parts) >= 2:
                specs[(n["id"], parts[0])] = parts[1]
    return specs


def split_endpoint(raw):
    s = str(raw or "")
    if ":" in s:
        node, port = s.split(":", 1)
        return node, port
    return s, None


def edge_segment_hits_box(a, b, box, margin=0.5):
    x0, y0, x1, y1 = box["x0"] + margin, box["y0"] + margin, box["x1"] - margin, box["y1"] - margin
    if x1 <= x0 or y1 <= y0:
        return False
    dx, dy = b[0] - a[0], b[1] - a[1]
    t0, t1 = 0.0, 1.0
    for p, q in ((-dx, a[0] - x0), (dx, x1 - a[0]), (-dy, a[1] - y0), (dy, y1 - a[1])):
        if p == 0.0:
            if q < 0.0:
                return False
        else:
            r = q / p
            if p < 0.0:
                if r > t1:
                    return False
                if r > t0:
                    t0 = r
            else:
                if r < t0:
                    return False
                if r < t1:
                    t1 = r
    return t1 > t0 + 1e-9


def structural_checks(fx, cand):
    issues = []
    fam = fx.get("family", "")
    graph = fx.get("graph", {})
    nodes_spec = graph.get("nodes", [])
    edges_spec = graph.get("edges", [])
    node_ids = [n["id"] for n in nodes_spec]
    c_nodes = cand.get("nodes") or {}
    boxes = {}
    for nid in node_ids:
        if nid not in c_nodes:
            issues.append(f"node {nid}: missing from layout")
            continue
        node = c_nodes[nid]
        for field in ("x", "y", "width", "height"):
            if not finite_num(node.get(field)):
                issues.append(f"node {nid}.{field}: non-finite/missing ({node.get(field)!r})")
        if any(not finite_num(node.get(k)) for k in ("x", "y", "width", "height")):
            continue
        b = box_of(node)
        if b["w"] <= 0.0 or b["h"] <= 0.0:
            issues.append(f"node {nid}: non-positive size {b['w']}x{b['h']}")
        boxes[nid] = b
    # No node-node overlap.
    present = [nid for nid in node_ids if nid in boxes]
    if fx.get("engine") != "elk-random":
        for i in range(len(present)):
            for j in range(i + 1, len(present)):
                a, b = boxes[present[i]], boxes[present[j]]
                if boxes_overlap(a, b):
                    issues.append(f"overlap: nodes {present[i]} and {present[j]} overlap")
    matched, err = layout_edges_map(edges_spec, cand.get("edges") or [], node_ids)
    if err:
        issues.append(err)
        matched = []
    c_edges = [le for (_, le, _) in matched]
    for idx, (fe, le, fi) in enumerate(matched):
        tail = normalize_endpoint(fe.get("tail", ""), node_ids)
        head = normalize_endpoint(fe.get("head", ""), node_ids)
        route = route_of(le)
        if len(route) < 2:
            issues.append(f"edge {idx} ({tail}->{head}): route has {len(route)} finite points (need >=2)")
            continue
        for pi, p in enumerate(route):
            if not (math.isfinite(p[0]) and math.isfinite(p[1])):
                issues.append(f"edge {idx} ({tail}->{head}).route[{pi}]: non-finite")
        if len(route) < 2:
            continue
        if fam != "d2-sequence2":
            for which, nid, point in (("tail", tail, route[0]), ("head", head, route[-1])):
                if nid not in boxes:
                    continue
                b = boxes[nid]
                dist = point_box_dist(point, b)
                depth = point_box_depth(point, b)
                # Route ends are trimmed back from the node border by the
                # renderer's arrowhead gap (about 12pt) and may start slightly
                # inside the border on some engines.
                tol_out = max(18.0, 0.3 * min(b["w"], b["h"]))
                tol_in = max(8.0, 0.2 * min(b["w"], b["h"]))
                if dist > tol_out:
                    issues.append(
                        f"attach: edge {idx} ({tail}->{head}): {which} endpoint {point} is {dist:.2f}pt from node {nid} box"
                    )
                elif depth > tol_in:
                    issues.append(
                        f"attach: edge {idx} ({tail}->{head}): {which} endpoint {point} lies {depth:.2f}pt inside node {nid}"
                    )
        # Orthogonality for fixtures that declare orthogonal routing.
        if fx.get("orthogonal"):
            for si in range(len(route) - 1):
                a, b = route[si], route[si + 1]
                seg = math.hypot(b[0] - a[0], b[1] - a[1])
                if seg <= 1e-6:
                    continue
                min_axis = min(abs(b[0] - a[0]), abs(b[1] - a[1]))
                if min_axis > max(0.05, 0.02 * seg):
                    issues.append(
                        f"edge {idx} ({tail}->{head}).route[{si}..{si+1}]: non-orthogonal segment {a}->{b}"
                    )
                    break
        # Route must not pass through unrelated node interiors (containment
        # avoidance) for grid/port orthogonal layouts.
        if fam in ("d2-grid", "d2-ports"):
            for nid in present:
                if nid in (tail, head):
                    continue
                for si in range(len(route) - 1):
                    if edge_segment_hits_box(route[si], route[si + 1], boxes[nid]):
                        issues.append(
                            f"edge {idx} ({tail}->{head}): segment {si} crosses unrelated node {nid}"
                        )
                        break
                else:
                    continue
                break
        # Labels: if fixture declares an edge label it must be emitted finite.
        if fe.get("label") not in (None, ""):
            lbl = le.get("label")
            if not isinstance(lbl, dict):
                issues.append(f"edge {idx} ({tail}->{head}): missing edge label {fe['label']!r}")
            else:
                if str(lbl.get("text", "")) != str(fe.get("label")):
                    issues.append(
                        f"edge {idx} ({tail}->{head}).label.text: {lbl.get('text')!r} != {fe.get('label')!r}"
                    )
                if lbl.get("has_position") and not (
                    finite_num(lbl.get("x")) and finite_num(lbl.get("y"))
                ):
                    issues.append(f"edge {idx} ({tail}->{head}).label: non-finite position")
        # Ports: explicit endpoint port side must match the route endpoint.
    if fam == "d2-ports":
        specs = port_specs(fx)
        for idx, (fe, le, fi) in enumerate(matched):
            route = route_of(le)
            if len(route) < 2:
                continue
            for which, raw_ep, point in (
                ("tail", fe.get("tail", ""), route[0]),
                ("head", fe.get("head", ""), route[-1]),
            ):
                nid, port = split_endpoint(raw_ep)
                if not port or nid not in boxes:
                    continue
                side = specs.get((nid, port))
                if side not in ("left", "right", "top", "bottom"):
                    continue
                b = boxes[nid]
                tol_side = max(4.0, 0.15 * min(b["w"], b["h"]))
                ok = {
                    "left": abs(point[0] - b["x0"]) <= tol_side,
                    "right": abs(point[0] - b["x1"]) <= tol_side,
                    "top": abs(point[1] - b["y0"]) <= tol_side,
                    "bottom": abs(point[1] - b["y1"]) <= tol_side,
                }[side]
                if not ok:
                    issues.append(
                        f"edge {idx} ({fe.get('tail')}->{fe.get('head')}): {which} endpoint {point} not on port side {side} of {nid}"
                    )
    # Direction/rank ordering for acyclic layered/DAG fixtures.
    orient = orientation_of(fx)
    if orient and fx.get("acyclic") is not False and fam in ("tala", "elk-layered", "dagre"):
        eps = 0.5
        for idx, (fe, le, fi) in enumerate(matched):
            tail = normalize_endpoint(fe.get("tail", ""), node_ids)
            head = normalize_endpoint(fe.get("head", ""), node_ids)
            if tail == head or tail not in boxes or head not in boxes:
                continue
            a, b = boxes[tail], boxes[head]
            ok = {
                "down": b["y"] > a["y"] + eps,
                "up": b["y"] < a["y"] - eps,
                "right": b["x"] > a["x"] + eps,
                "left": b["x"] < a["x"] - eps,
            }[orient]
            if not ok:
                issues.append(
                    f"edge {idx} ({tail}->{head}): violates direction {orient} "
                    f"({a['x']:.1f},{a['y']:.1f}) -> ({b['x']:.1f},{b['y']:.1f})"
                )
    # Grid alignment.
    if fam == "d2-grid":
        rows = int(graph_attr(fx, "grid-rows") or 0)
        cols = int(graph_attr(fx, "grid-columns") or 0)
        if rows > 0 and cols > 0 and len(node_ids) == rows * cols:
            tol = 2.0
            for r in range(rows):
                row = [boxes[node_ids[r * cols + c]] for c in range(cols) if node_ids[r * cols + c] in boxes]
                if row:
                    for b in row[1:]:
                        if abs(b["y"] - row[0]["y"]) > tol:
                            issues.append(
                                f"grid row {r}: nodes not y-aligned ({row[0]['y']:.2f} vs {b['y']:.2f})"
                            )
                            break
            for c in range(cols):
                col = [boxes[node_ids[r * cols + c]] for r in range(rows) if node_ids[r * cols + c] in boxes]
                if col:
                    for b in col[1:]:
                        if abs(b["x"] - col[0]["x"]) > tol:
                            issues.append(
                                f"grid column {c}: nodes not x-aligned ({col[0]['x']:.2f} vs {b['x']:.2f})"
                            )
                            break
            for r in range(rows - 1):
                a = boxes[node_ids[r * cols]]
                b = boxes[node_ids[(r + 1) * cols]]
                if b["y"] <= a["y"] + 0.5:
                    issues.append(f"grid row {r}->{r+1}: row y does not increase downward")
            for c in range(cols - 1):
                a = boxes[node_ids[c]]
                b = boxes[node_ids[c + 1]]
                if b["x"] <= a["x"] + 0.5:
                    issues.append(f"grid column {c}->{c+1}: column x does not increase rightward")
    # Near relative placement.
    if fam == "near":
        near_nodes = {}
        base_boxes = []
        for n in nodes_spec:
            nid = n["id"]
            if nid not in boxes:
                continue
            npos = (n.get("attrs") or {}).get("near")
            if npos:
                near_nodes[nid] = npos
            else:
                base_boxes.append(boxes[nid])
        if base_boxes:
            bx0 = min(b["x0"] for b in base_boxes)
            by0 = min(b["y0"] for b in base_boxes)
            bx1 = max(b["x1"] for b in base_boxes)
            by1 = max(b["y1"] for b in base_boxes)
            tol = 2.0
            for nid, pos in near_nodes.items():
                b = boxes[nid]
                checks = {
                    "top-center": b["y1"] <= by0 + tol and bx0 - tol <= b["x"] <= bx1 + tol,
                    "bottom-center": b["y0"] >= by1 - tol and bx0 - tol <= b["x"] <= bx1 + tol,
                    "center-left": b["x1"] <= bx0 + tol and by0 - tol <= b["y"] <= by1 + tol,
                    "center-right": b["x0"] >= bx1 - tol and by0 - tol <= b["y"] <= by1 + tol,
                    "top-left": b["y1"] <= by0 + tol and b["x1"] <= bx0 + tol,
                    "top-right": b["y1"] <= by0 + tol and b["x0"] >= bx1 - tol,
                    "bottom-left": b["y0"] >= by1 - tol and b["x1"] <= bx0 + tol,
                    "bottom-right": b["y0"] >= by1 - tol and b["x0"] >= bx1 - tol,
                }
                if not checks.get(pos, False):
                    issues.append(f"near node {nid} ({pos}): wrong placement relative to base bbox")
    # Sequence2: regular messages are horizontal between lifelines; actors distinct rows.
    if fam == "d2-sequence2":
        actors = [boxes[nid] for nid in node_ids if nid in boxes]
        for i in range(len(actors)):
            for j in range(i + 1, len(actors)):
                if abs(actors[i]["x"] - actors[j]["x"]) < 1.0:
                    issues.append(f"sequence actors {node_ids[i]} and {node_ids[j]} share lifeline x")
        for idx, (fe, le, fi) in enumerate(matched):
            tail = normalize_endpoint(fe.get("tail", ""), node_ids)
            head = normalize_endpoint(fe.get("head", ""), node_ids)
            if tail == head:
                continue
            attrs = fe.get("attrs") or {}
            if attrs.get("sequence-kind") in ("async", "self", "interval", "create", "delete"):
                continue
            route = route_of(le)
            if len(route) >= 2 and abs(route[0][1] - route[-1][1]) > 2.0:
                issues.append(
                    f"edge {idx} ({tail}->{head}): message route not horizontal y {route[0][1]:.2f} vs {route[-1][1]:.2f}"
                )
            if len(route) >= 2:
                if tail in boxes and abs(route[0][0] - boxes[tail]["x"]) > 2.0:
                    issues.append(
                        f"edge {idx} ({tail}->{head}): message starts at x {route[0][0]:.2f} not lifeline {tail} x {boxes[tail]['x']:.2f}"
                    )
                if head in boxes and abs(route[-1][0] - boxes[head]["x"]) > 2.0:
                    issues.append(
                        f"edge {idx} ({tail}->{head}): message ends at x {route[-1][0]:.2f} not lifeline {head} x {boxes[head]['x']:.2f}"
                    )
    # Candidate must not contain non-finite coordinates anywhere in nodes/edges.
    for eidx, le in enumerate(cand.get("edges") or []):
        for pi, p in enumerate(route_of(le)):
            if not (math.isfinite(p[0]) and math.isfinite(p[1])):
                issues.append(f"layout edge {eidx}.route[{pi}]: non-finite")
    return issues, boxes, matched


def metrics_and_diffs(fx, cand, gold, cand_boxes, matched, edges_before):
    node_ids = [n["id"] for n in fx.get("graph", {}).get("nodes", [])]
    g_nodes = gold.get("nodes") or {}
    common = [nid for nid in node_ids if nid in cand_boxes and nid in g_nodes]
    metrics = {}
    diffs = []
    if not common:
        return {"node_center_max_delta": float("inf"), "node_size_max_delta": float("inf"), "route_hausdorff_max": float("inf"), "route_endpoint_max_delta": float("inf"), "label_max_delta": 0.0, "total_route_length_delta_pct": 0.0}, ["no common nodes between candidate and golden"]
    cmin_x = min(cand_boxes[nid]["x0"] for nid in common)
    cmin_y = min(cand_boxes[nid]["y0"] for nid in common)
    gboxes = {nid: box_of(g_nodes[nid]) for nid in common}
    gmin_x = min(gboxes[nid]["x0"] for nid in common)
    gmin_y = min(gboxes[nid]["y0"] for nid in common)
    off_x, off_y = gmin_x - cmin_x, gmin_y - cmin_y
    metrics["align_offset"] = [off_x, off_y]
    max_center = 0.0
    max_size = 0.0
    for nid in common:
        cb, gb = cand_boxes[nid], gboxes[nid]
        dx = (cb["x"] + off_x) - gb["x"]
        dy = (cb["y"] + off_y) - gb["y"]
        center_d = math.hypot(dx, dy)
        size_d = max(abs(cb["w"] - gb["w"]), abs(cb["h"] - gb["h"]))
        if center_d > max_center:
            max_center = center_d
        if size_d > max_size:
            max_size = size_d
        if center_d > 1e-6 and len(diffs) < 6:
            diffs.append(
                f"node {nid}: center delta ({dx:+.3f},{dy:+.3f}) d={center_d:.3f} | "
                f"candidate ({cb['x']+off_x:.2f},{cb['y']+off_y:.2f}) golden ({gb['x']:.2f},{gb['y']:.2f})"
            )
    metrics["node_center_max_delta"] = max_center
    metrics["node_size_max_delta"] = max_size
    # Edges: match golden edges to fixture.
    gold_matched, gerr = layout_edges_map(
        fx.get("graph", {}).get("edges", []), gold.get("edges") or [], node_ids
    )
    if gerr:
        diffs.append(f"golden edges: {gerr}")
        metrics["route_hausdorff_max"] = float("inf")
        metrics["route_endpoint_max_delta"] = float("inf")
        metrics["total_route_length_delta_pct"] = float("inf")
    else:
        g_edges = [ge for (_, ge, _) in gold_matched]
        max_h = 0.0
        max_ep = 0.0
        max_lbl = 0.0
        c_len_total = 0.0
        g_len_total = 0.0
        for i in range(len(matched)):
            fe, ce, _ = matched[i]
            ge = g_edges[i]
            cr = [(p[0] + off_x, p[1] + off_y) for p in route_of(ce)]
            gr = route_of(ge)
            if not cr:
                diffs.append(f"edge {i} ({fe.get('tail')}->{fe.get('head')}): missing candidate route")
                max_h = float("inf")
                continue
            if not gr:
                # Some reference layouts (e.g. ELK box/fixed/random) do not
                # emit edge sections at all; route geometry is unscored while
                # the candidate route is still checked structurally.
                continue
            h = polyline_hausdorff(cr, gr)
            ep = max(
                math.hypot(cr[0][0] - gr[0][0], cr[0][1] - gr[0][1]),
                math.hypot(cr[-1][0] - gr[-1][0], cr[-1][1] - gr[-1][1]),
            )
            if h > max_h:
                max_h = h
            if ep > max_ep:
                max_ep = ep
            c_len_total += polyline_length(cr)
            g_len_total += polyline_length(gr)
            if h > 1e-6 and len(diffs) < 10:
                diffs.append(
                    f"edge {i} ({fe.get('tail')}->{fe.get('head')}): route hausdorff {h:.3f}pt "
                    f"endpoint delta {ep:.3f}pt (cand {len(cr)} pts, golden {len(gr)} pts)"
                )
            if fe.get("label") not in (None, ""):
                cl = ce.get("label")
                gl = ge.get("label")
                if isinstance(gl, dict) and isinstance(cl, dict):
                    if cl.get("text") != gl.get("text"):
                        diffs.append(
                            f"edge {i}.label.text: {cl.get('text')!r} != golden {gl.get('text')!r}"
                        )
                        max_lbl = float("inf")
                    elif cl.get("has_position") and gl.get("has_position"):
                        ld = math.hypot(
                            (float(cl.get("x", 0)) + off_x) - float(gl.get("x", 0)),
                            (float(cl.get("y", 0)) + off_y) - float(gl.get("y", 0)),
                        )
                        if ld > max_lbl:
                            max_lbl = ld
                        if ld > 1e-6 and len(diffs) < 12:
                            diffs.append(f"edge {i}.label: position delta {ld:.3f}pt")
                elif isinstance(gl, dict) and not isinstance(cl, dict):
                    diffs.append(f"edge {i}.label: candidate missing label position/text")
                    max_lbl = float("inf")
        metrics["route_hausdorff_max"] = max_h
        metrics["route_endpoint_max_delta"] = max_ep
        metrics["label_max_delta"] = max_lbl
        if g_len_total > 1e-9:
            metrics["total_route_length_delta_pct"] = abs(c_len_total - g_len_total) / g_len_total * 100.0
        else:
            metrics["total_route_length_delta_pct"] = 0.0 if c_len_total <= 1e-9 else 100.0
    return metrics, diffs


def tolerances_for(fx):
    tol = dict(DEFAULT_TOLERANCES)
    tol.update(GROUP_DEFAULTS.get(fx.get("family", ""), {}))
    tol.update(fx.get("tolerances") or {})
    return tol


def geometry_status(fx, metrics):
    tol = tolerances_for(fx)
    checks = {
        "node_center": metrics.get("node_center_max_delta", float("inf")),
        "node_size": metrics.get("node_size_max_delta", float("inf")),
        "route": metrics.get("route_hausdorff_max", float("inf")),
        "label": metrics.get("label_max_delta", float("inf")),
        "total_route_pct": metrics.get("total_route_length_delta_pct", float("inf")),
    }
    failed = {k: (v, tol.get(k, 0.0)) for k, v in checks.items() if not (isinstance(v, (int, float)) and v <= tol.get(k, 0.0))}
    return failed


def baseline_regression(metrics, baseline, manifest):
    pct = float(manifest.get("max_regression_pct", 10.0))
    abs_allow = float(manifest.get("max_regression_abs", 2.0))
    worse = []
    for key in ("node_center_max_delta", "node_size_max_delta", "route_hausdorff_max", "route_endpoint_max_delta", "label_max_delta", "total_route_length_delta_pct"):
        cur = metrics.get(key, float("inf"))
        base = float(baseline.get(key, 0.0))
        if not math.isfinite(cur):
            worse.append((key, base, cur, float("inf")))
            continue
        limit = base + max(abs_allow, base * pct / 100.0)
        if cur > limit + 1e-9:
            worse.append((key, base, cur, limit))
    return worse


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixtures", default=str(Path(__file__).resolve().parent / "fixtures"))
    ap.add_argument("--candidate-dir", required=True)
    ap.add_argument("--goldens", default=str(Path(__file__).resolve().parent / "goldens"))
    ap.add_argument("--known-gaps", default=str(Path(__file__).resolve().parent / "known-gaps.json"))
    ap.add_argument("--report", default="")
    ap.add_argument("--update-known-gaps", action="store_true")
    ap.add_argument("--record-gap", default="")
    ap.add_argument("--reason", default="")
    ap.add_argument("--quiet", action="store_true")
    args = ap.parse_args()

    fixtures_dir = Path(args.fixtures)
    cand_dir = Path(args.candidate_dir)
    goldens_dir = Path(args.goldens)
    gaps_path = Path(args.known_gaps)
    manifest = load_json(gaps_path) if gaps_path.exists() else {"schema": 1, "max_regression_pct": 10.0, "max_regression_abs": 2.0, "entries": {}}
    entries = manifest.setdefault("entries", {})
    fixture_files = sorted(fixtures_dir.glob("*.json"))
    fixture_ids = {load_json(p)["id"] for p in fixture_files}
    golden_files = {p.stem for p in goldens_dir.glob("*.json")}
    errors = []
    for fid in sorted(golden_files - fixture_ids):
        errors.append(f"orphan golden without fixture: {fid}")
    for fid in sorted(set(entries) - fixture_ids):
        errors.append(f"known-gaps entry without fixture: {fid}")
    rows = []
    fail_count = gap_count = pass_count = resolved_count = 0
    record_metrics = {}
    for fp in fixture_files:
        fx = load_json(fp)
        fid = fx["id"]
        fam = fx.get("family", "?")
        row = {"id": fid, "family": fam, "status": "pass", "issues": [], "metrics": {}, "diffs": []}
        cand_path = cand_dir / f"{fid}.json"
        if not cand_path.exists():
            row["status"] = "fail"
            row["issues"].append(f"missing candidate layout: {cand_path}")
        elif fid not in golden_files:
            row["status"] = "fail"
            row["issues"].append("missing golden layout")
        else:
            cand = load_json(cand_path)
            gold = load_json(goldens_dir / f"{fid}.json")
            if cand.get("fixture") != fid:
                row["issues"].append(f"candidate fixture id mismatch: {cand.get('fixture')!r}")
            issues, cboxes, matched = structural_checks(fx, cand)
            entry_allowed = entries.get(fid, {}).get("allowed_overlap_pairs", [])
            if entry_allowed:
                allowed_pairs = {tuple(sorted(pair)) for pair in entry_allowed}
                kept = []
                for issue in issues:
                    if issue.startswith("overlap: nodes "):
                        rest = issue[len("overlap: nodes "):]
                        pair_txt = rest.split(" overlap", 1)[0]
                        parts = pair_txt.split(" and ")
                        if len(parts) == 2 and tuple(sorted(parts)) in allowed_pairs:
                            continue
                    kept.append(issue)
                issues = kept
            row["issues"].extend(issues)
            if matched is None:
                matched = []
            metrics, diffs = metrics_and_diffs(fx, cand, gold, cboxes, matched, None)
            row["metrics"] = metrics
            record_metrics[fid] = metrics
            failed = geometry_status(fx, metrics)
            entry = entries.get(fid)
            if issues:
                row["status"] = "fail"
                row["diffs"].extend(diffs[:5])
            elif not failed:
                row["status"] = "pass"
                if entry is not None:
                    row["status"] = "resolved"
                    resolved_count += 1
                else:
                    pass_count += 1
                if entry is not None and args.update_known_gaps:
                    entry["baseline"] = {k: v for k, v in metrics.items() if k != "align_offset"}
            else:
                row["diffs"].extend(diffs[:8])
                if entry is None:
                    row["status"] = "fail"
                    fail_count += 1
                    row["issues"].append(
                        "golden geometry outside tolerance: " + ", ".join(f"{k}={v:.3f}>{t}" if math.isfinite(v) else f"{k}=inf>{t}" for k, (v, t) in failed.items())
                    )
                else:
                    worse = baseline_regression(metrics, entry.get("baseline", {}), manifest)
                    if worse and not args.update_known_gaps:
                        row["status"] = "fail"
                        fail_count += 1
                        row["issues"].append(
                            "known-gap regression beyond baseline: "
                            + ", ".join(f"{k} {cur:.3f} > {lim:.3f} (base {base:.3f})" for k, base, cur, lim in worse)
                        )
                    else:
                        row["status"] = "known-gap"
                        gap_count += 1
                        if args.update_known_gaps:
                            entry["baseline"] = {k: v for k, v in metrics.items() if k != "align_offset"}
                        # If improved, refresh baseline only on explicit update.
                        if metrics.get("node_center_max_delta", 0) + metrics.get("route_hausdorff_max", 0) < (
                            entry.get("baseline", {}).get("node_center_max_delta", 0)
                            + entry.get("baseline", {}).get("route_hausdorff_max", 0)
                        ):
                            row["improved"] = True
        rows.append(row)
        if row["status"] == "fail":
            fail_count = fail_count  # counted above; fallback below handles missing/other
    # Count statuses robustly.
    fail_count = sum(1 for r in rows if r["status"] == "fail")
    gap_count = sum(1 for r in rows if r["status"] == "known-gap")
    pass_count = sum(1 for r in rows if r["status"] == "pass")
    resolved_count = sum(1 for r in rows if r["status"] == "resolved")

    if args.record_gap:
        fid = args.record_gap
        if fid not in record_metrics:
            sys.exit(f"--record-gap: no metrics for fixture {fid}")
        if not args.reason:
            sys.exit("--record-gap requires --reason")
        entries[fid] = {
            "reason": args.reason,
            "baseline": {k: v for k, v in record_metrics[fid].items() if k != "align_offset"},
        }
        print(f"recorded known gap {fid}: {args.reason}")
    if args.update_known_gaps or args.record_gap:
        manifest["entries"] = dict(sorted(entries.items()))
        gaps_path.write_text(json.dumps(manifest, indent=2) + "\n")
        print(f"updated {gaps_path}")

    fam_counts = {}
    for r in rows:
        fc = fam_counts.setdefault(r["family"], {"fixtures": 0, "pass": 0, "gap": 0, "resolved": 0, "fail": 0})
        fc["fixtures"] += 1
        key = {"pass": "pass", "known-gap": "gap", "resolved": "resolved", "fail": "fail"}[r["status"]]
        fc[key] += 1
    if not args.quiet:
        for r in rows:
            if r["status"] == "fail":
                print(f"FAIL {r['id']} ({r['family']}):")
                for issue in r["issues"][:8]:
                    print(f"  - {issue}")
                for d in r["diffs"][:5]:
                    print(f"  diff: {d}")
            elif r["status"] == "resolved":
                print(f"RESOLVED {r['id']} ({r['family']}): known-gap entry now within tolerance")
        for e in errors:
            print(f"ERROR {e}")
        print(
            f"layout-oracle: {len(rows)} fixtures | pass={pass_count} resolved={resolved_count} "
            f"known-gap={gap_count} fail={fail_count} manifest-errors={len(errors)}"
        )
        for fam, c in sorted(fam_counts.items()):
            print(
                f"  {fam:13s} fixtures={c['fixtures']} pass={c['pass']} gap={c['gap']} "
                f"resolved={c['resolved']} fail={c['fail']}"
            )
        improved = [r["id"] for r in rows if r.get("improved")]
        if improved:
            print("known-gap improvements beyond baseline (run --update-known-gaps to record): " + ", ".join(improved))
    if args.report:
        p = Path(args.report)
        p.parent.mkdir(parents=True, exist_ok=True)
        lines = [
            "# Layout oracle differential report",
            "",
            f"Fixtures: {len(rows)} | pass={pass_count} resolved={resolved_count} known-gap={gap_count} fail={fail_count}",
            "",
            "| Fixture | Family | Status | node Δ | size Δ | route H | label Δ | len Δ% |",
            "|---|---|---|---:|---:|---:|---:|---:|",
        ]
        for r in rows:
            m = r.get("metrics", {})
            def fnum(k):
                v = m.get(k)
                if v is None:
                    return "-"
                return f"{v:.2f}" if isinstance(v, (int, float)) and math.isfinite(v) else "inf"
            lines.append(
                f"| {r['id']} | {r['family']} | {r['status']} | {fnum('node_center_max_delta')} | "
                f"{fnum('node_size_max_delta')} | {fnum('route_hausdorff_max')} | "
                f"{fnum('label_max_delta')} | {fnum('total_route_length_delta_pct')} |"
            )
        details = [r for r in rows if r["status"] in ("fail", "resolved") or r["diffs"]]
        if details:
            lines += ["", "## Details", ""]
            for r in details:
                lines.append(f"### {r['id']} ({r['family']}) — {r['status']}")
                for issue in r["issues"][:20]:
                    lines.append(f"- issue: {issue}")
                for d in r["diffs"][:20]:
                    lines.append(f"- diff: {d}")
                if r["id"] in entries:
                    lines.append(f"- known-gap reason: {entries[r['id']].get('reason', '')}")
                lines.append("")
        p.write_text("\n".join(lines) + "\n")
        if not args.quiet:
            print(f"report: {p}")
    if errors or fail_count:
        sys.exit(1)


if __name__ == "__main__":
    main()
