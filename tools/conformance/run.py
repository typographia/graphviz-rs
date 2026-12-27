#!/usr/bin/env python3
"""Dialect conformance harness: parse acceptance + pixel parity.

Runs the graphviz-rs external frontends over the reference projects'
fixture corpora and, where the reference project ships a rendered SVG,
compares rasterized output pixel-for-pixel.

Usage:
  tools/conformance/run.py [--root /home/nzinfo/src.diagram-port]
                           [--dialect plantuml|mermaid|d2|textusm]
                           [--no-pixel] [--jobs N]

Exit status is 0 only when the report was produced; conformance gaps are
printed in the summary (this is a measurement gate, not a fixture-specific
workaround).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CARGO = os.environ.get("CARGO", "cargo")
RESVG = os.environ.get("RESVG", "resvg")


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def collect(root: Path, suffix: str) -> list[Path]:
    if not root.exists():
        return []
    return sorted(p for p in root.rglob(f"*{suffix}") if p.is_file())


def sanitize_name(rel: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "_", rel)


FAMILY_TOKENS = [
    "activity", "sequence", "class", "state", "er", "mindmap",
    "architecture", "requirement", "flowchart", "grid", "near",
    "legend", "sketch", "theme", "markdown", "component", "object",
    "usecase", "deployment", "chart", "gantt", "pie", "timeline",
    "wbs", "json", "yaml", "salt", "ditaa", "nwdiag", "archimate",
    "bpm", "files", "flow", "wire", "regex", "hcl", "ebnf", "math",
    "latex", "project", "syntax",
]


def infer_family(entry: dict) -> str:
    """Fallback capability family from the fixture label/path.

    Successful renders carry the authoritative family from the scene builder;
    this fallback only classifies parse failures that never reach a scene.
    """
    source = entry.get("source")
    text = f"{entry.get('label') or ''} {source.name if source else ''} {source.parent.name if source else ''}".lower()
    for token in FAMILY_TOKENS:
        pattern = rf"(^|[^a-z0-9]){re.escape(token)}($|[^a-z0-9])"
        if re.search(pattern, text):
            return token
    return "graph"


def add_plantuml(root: Path, corpus: dict, manifest: list):
    tests = root / "plantuml-rs/crate/tests"
    fixtures = tests / "fixtures"
    if not fixtures.exists():
        return
    index = {}
    index_path = tests / "reference/INDEX.tsv"
    if index_path.exists():
        for line in index_path.read_text(errors="replace").splitlines():
            if not line.strip() or line.startswith("#"):
                continue
            parts = line.split("\t")
            if len(parts) == 2:
                index[parts[0]] = tests / parts[1]
    for p in collect(fixtures, ".puml"):
        rel = p.relative_to(tests).as_posix()
        ref = index.get(rel)
        if ref is None or not ref.exists():
            cand = tests / "reference" / p.relative_to(fixtures).with_suffix(".svg")
            ref = cand if cand.exists() else None
        corpus["plantuml"].append({"source": p, "ref": ref, "label": rel})
        out = f"plantuml/{sanitize_name(rel)}.svg"
        manifest.append(("plantuml", p, out))


def add_mermaid(root: Path, corpus: dict, manifest: list):
    renderer = root / "mermaid-rs-renderer"
    dirs = [
        renderer / "tests/fixtures",
        renderer / "docs/comparison_sources",
        renderer / "benches/fixtures",
        renderer / "benches/typical",
        root / "supramark/crates/mermaid-little/tests/ext_fixtures",
    ]
    seen = set()
    for d in dirs:
        for p in collect(d, ".mmd"):
            if p in seen:
                continue
            seen.add(p)
            ref = None
            if d == renderer / "docs/comparison_sources":
                cand = renderer / "docs/comparisons" / f"{p.stem}_official.svg"
                if cand.exists():
                    ref = cand
            try:
                label = p.relative_to(root).as_posix()
            except ValueError:
                label = p.name
            corpus["mermaid"].append({"source": p, "ref": ref})
            out = f"mermaid/{sanitize_name(label)}.svg"
            manifest.append(("mermaid", p, out))


def add_d2(root: Path, corpus: dict, manifest: list, workdir: Path):
    tests = root / "d2-rs/d2/tests"
    data = tests / "e2e_testdata"
    if not data.exists():
        return
    e2e_dir = workdir / "sources/d2"
    e2e_dir.mkdir(parents=True, exist_ok=True)
    # Literal .d2 fixture files.
    for p in collect(data, ".d2"):
        rel = p.relative_to(data).as_posix()
        corpus["d2"].append({"source": p, "ref": None})
        manifest.append(("d2", p, f"d2/{sanitize_name(rel)}.svg"))
    # Go e2e cases (script + reference SVG).
    cases_path = tests / "e2e_dagre_svg_cases.json"
    if cases_path.exists():
        try:
            cases = json.loads(cases_path.read_text())
        except Exception:
            cases = []
        for idx, case in enumerate(cases):
            if case.get("expected_kind") != "svg":
                continue
            rel = case.get("svg_relpath")
            if not rel:
                continue
            ref = data / rel
            if not ref.exists():
                continue
            name = f"{idx:04d}_{sanitize_name(case.get('family',''))}_{sanitize_name(case.get('name','case'))}.d2"
            src = e2e_dir / name
            src.write_text(case.get("script", ""))
            corpus["d2"].append({
                "source": src,
                "ref": ref,
                "label": f"e2e/{case.get('family')}/{case.get('name')}",
                "theme_id": case.get("theme_id", 0),
                "sketch": case.get("sketch", False),
            })
            manifest.append(("d2", src, f"d2/e2e_{name}.svg"))


def add_textusm(root: Path, corpus: dict, manifest: list):
    return


def rasterize(svg: Path, png: Path) -> tuple[bool, str]:
    res = run([RESVG, "--zoom", "1", str(svg), str(png)])
    if res.returncode != 0:
        return False, (res.stderr or res.stdout).strip()[:300]
    return True, ""


def svg_canvas_size(path: Path):
    try:
        head = path.read_text(errors="replace")[:4096]
    except OSError:
        return None
    m = re.search(r"<svg\b[^>]*>", head)
    if not m:
        return None
    tag = m.group(0)
    vb = re.search(r'viewBox="([^"]+)"', tag)
    if vb:
        parts = vb.group(1).replace(",", " ").split()
        if len(parts) == 4:
            try:
                return float(parts[2]), float(parts[3])
            except ValueError:
                pass
    w = re.search(r'\bwidth="([0-9.]+)', tag)
    h = re.search(r'\bheight="([0-9.]+)', tag)
    if w and h:
        try:
            return float(w.group(1)), float(h.group(1))
        except ValueError:
            return None
    return None


def ceil_size(size):
    import math
    if size is None:
        return None
    return math.ceil(size[0]), math.ceil(size[1])


def pixel_equal(a: Path, b: Path, tmp: Path, key: str) -> dict:
    oa_size = ceil_size(svg_canvas_size(a))
    ob_size = ceil_size(svg_canvas_size(b))
    if oa_size is not None and ob_size is not None and oa_size != ob_size:
        return {
            "status": "size_diff",
            "ours_size": list(oa_size),
            "ref_size": list(ob_size),
        }
    pa, pb = tmp / f"{key}_a.png", tmp / f"{key}_b.png"
    oka, ea = rasterize(a, pa)
    okb, eb = rasterize(b, pb)
    if not oka or not okb:
        return {"status": "raster_error", "error": ea or eb}
    try:
        from PIL import Image
    except Exception as e:
        return {"status": "no_pil", "error": str(e)}

    def png_size(path: Path):
        with open(path, "rb") as f:
            head = f.read(24)
        if len(head) < 24 or head[:8] != b"\x89PNG\r\n\x1a\n":
            return None
        return int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")

    try:
        ia = Image.open(pa)
        ib = Image.open(pb)
        oa_size, ob_size = ia.size, ib.size
    except Image.DecompressionBombError:
        oa_size, ob_size = png_size(pa), png_size(pb)
        if oa_size is None or ob_size is None:
            return {"status": "raster_error", "error": "unreadable image"}
        if oa_size != ob_size:
            return {
                "status": "size_diff",
                "ours_size": list(oa_size),
                "ref_size": list(ob_size),
            }
        return {"status": "raster_error", "error": "image exceeds raster limit"}
    ia = ia.convert("RGBA")
    ib = ib.convert("RGBA")
    if ia.size != ib.size:
        return {
            "status": "size_diff",
            "ours_size": list(ia.size),
            "ref_size": list(ib.size),
        }
    ba, bb = ia.tobytes(), ib.tobytes()
    if ba == bb:
        return {"status": "equal"}
    total = ia.size[0] * ia.size[1]
    from PIL import ImageChops
    d = ImageChops.difference(ia, ib)
    r, g, b, a = d.split()
    m = ImageChops.lighter(ImageChops.lighter(r, g), ImageChops.lighter(b, a))
    hist = m.histogram()
    diff = total - hist[0]
    return {
        "status": "pixel_diff",
        "diff_pixels": diff,
        "total_pixels": total,
        "diff_ratio": round(diff / total, 6) if total else 1.0,
    }


def read_capabilities(helper: Path) -> dict:
    res = run([str(helper), "--capabilities"], cwd=REPO)
    if res.returncode != 0:
        return {}
    registered = {}
    for line in res.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) != 7:
            continue
        dialect, family, plugin, status, invariant, style, emitter = parts
        registered.setdefault(dialect, {})[family] = {
            "layout_plugin": plugin,
            "layout_status": status,
            "layout_invariant": invariant,
            "style_resolver": style,
            "emitter": emitter,
        }
    return registered


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default="/home/nzinfo/src.diagram-port")
    ap.add_argument("--out", default=str(REPO / "target/conformance"))
    ap.add_argument("--dialect", action="append", default=[])
    ap.add_argument("--no-pixel", action="store_true")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--manifest-only", action="store_true")
    args = ap.parse_args()

    root = Path(args.root)
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    workdir = Path(tempfile.mkdtemp(prefix="dialect-conformance-"))
    corpus = {"plantuml": [], "mermaid": [], "d2": [], "textusm": []}
    manifest: list[tuple[str, Path, str]] = []

    add_plantuml(root, corpus, manifest)
    add_mermaid(root, corpus, manifest)
    add_d2(root, corpus, manifest, workdir)
    add_textusm(root, corpus, manifest)

    wanted = set(args.dialect)
    if wanted:
        manifest = [m for m in manifest if m[0] in wanted]

    if not manifest:
        print(f"no fixtures found under {root}", file=sys.stderr)
        return 1

    manifest_path = workdir / "manifest.tsv"
    manifest_path.write_text(
        "".join(f"{f}\t{src}\t{out / dst}\n" for f, src, dst in manifest)
    )

    print(f"building dialect2svg helper... ({len(manifest)} fixtures)")
    build = run(
        [
            CARGO, "build", "-q", "-p", "graphviz-rs",
            "--example", "dialect2svg",
            "--features", "text-plantuml,text-mermaid,text-d2,text-textusm",
        ],
        cwd=REPO,
    )
    if build.returncode != 0:
        print(build.stderr, file=sys.stderr)
        return 1
    helper = REPO / "target/debug/examples/dialect2svg"
    if not helper.exists():
        # Custom CARGO_TARGET_DIR support
        res = run([CARGO, "metadata", "--format-version=1", "--no-deps"], cwd=REPO)
        try:
            td = json.loads(res.stdout).get("target_directory")
        except Exception:
            td = None
        if td:
            helper = Path(td) / "debug/examples/dialect2svg"
    registered = read_capabilities(helper)
    print("rendering...")
    render_res = run([str(helper), "--manifest", str(manifest_path)], cwd=REPO)
    statuses = {}
    for line in render_res.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) >= 5:
            statuses[(parts[0], parts[1])] = (parts[2], parts[3], parts[4])
        elif len(parts) == 4:
            statuses[(parts[0], parts[1])] = (parts[2], parts[3], "")
        elif len(parts) == 3:
            statuses[(parts[0], parts[1])] = (parts[2], "", "")

    if args.manifest_only:
        print(f"manifest: {manifest_path}")
        return 0

    manifest_dst = {(f, str(src)): dst for f, src, dst in manifest}
    report = {}
    for dialect in ["plantuml", "mermaid", "d2", "textusm"]:
        entries = corpus[dialect]
        if wanted and dialect not in wanted:
            continue
        total = len(entries)
        ok = 0
        errors = Counter()
        error_samples = []
        error_rows = []
        ref_status = Counter()
        families = {}
        pixel_diffs = []
        pixel_ok = 0
        pixel_total = 0
        ref_total = 0
        for idx, entry in enumerate(entries):
            src = str(entry["source"])
            st, msg, scene_family = statuses.get(
                (dialect, src), ("missing", "not rendered", "")
            )
            family = (
                scene_family
                if scene_family and scene_family != "unknown"
                else infer_family(entry)
            )
            frow = families.setdefault(family, {
                "parse_total": 0,
                "parse_ok": 0,
                "reference_total": 0,
                "pixel_total": 0,
                "pixel_ok": 0,
                "statuses": {},
            })
            frow["parse_total"] += 1
            parsed_ok = st in ("ok", "render_err")
            if parsed_ok:
                ok += 1
                frow["parse_ok"] += 1
            if st != "ok":
                # Group errors by normalized message prefix with digits masked.
                norm = re.sub(r"\d+", "N", msg)
                norm = norm.split(":", 2)
                key = (st + ": " + (norm[2].strip() if len(norm) > 2 else msg)).strip()[:120]
                errors[key] += 1
                if len(error_samples) < 20:
                    error_samples.append({
                        "source": str(entry["source"]),
                        "stage": st,
                        "family": family,
                        "error": msg[:240],
                    })
                if st != "render_err":
                    error_rows.append(f"{st}\t{entry['source']}\t{msg}")
            ref = entry.get("ref")
            if ref is None:
                continue
            ref_total += 1
            frow["reference_total"] += 1
            if st != "ok":
                status = "parse_error" if not parsed_ok else "render_error"
                ref_status[status] += 1
                frow["statuses"][status] = frow["statuses"].get(status, 0) + 1
                continue
            if args.no_pixel:
                ref_status["rendered"] += 1
                frow["statuses"]["rendered"] = frow["statuses"].get("rendered", 0) + 1
                continue
            out_svg = out / manifest_dst[(dialect, src)] if (dialect, src) in manifest_dst else None
            if out_svg is None or not out_svg.exists():
                ref_status["missing_output"] += 1
                frow["statuses"]["missing_output"] = frow["statuses"].get("missing_output", 0) + 1
                continue
            key = f"{dialect}_{idx}"
            res = pixel_equal(out_svg, ref, workdir, key)
            ref_status[res["status"]] += 1
            frow["statuses"][res["status"]] = frow["statuses"].get(res["status"], 0) + 1
            pixel_total += 1
            frow["pixel_total"] += 1
            if res["status"] == "equal":
                pixel_ok += 1
                frow["pixel_ok"] += 1
            else:
                pixel_diffs.append({
                    "source": str(entry["source"]),
                    "ref": str(ref),
                    "label": entry.get("label"),
                    "family": family,
                    **res,
                })
        report[dialect] = {
            "parse_total": total,
            "parse_ok": ok,
            "parse_rate": round(ok / total, 4) if total else None,
            "parse_errors": dict(errors.most_common(20)),
            "parse_error_samples": error_samples,
            "reference_total": ref_total,
            "reference_status": dict(ref_status),
            "pixel_ok": pixel_ok,
            "pixel_total": pixel_total,
            "pixel_diff_samples": pixel_diffs[:20],
            "families": families,
        }
        print()
        print(f"== {dialect}: parse {ok}/{total} ({report[dialect]['parse_rate']})")
        if errors:
            for k, v in errors.most_common(12):
                print(f"   parse-error {v:4d}  {k}")
        if ref_total:
            print(f"   reference cases: {ref_total}  status: {dict(ref_status)}")
            for fam, row in sorted(families.items()):
                print(
                    f"   family {fam}: parse {row['parse_ok']}/{row['parse_total']}, "
                    f"pixel {row['pixel_ok']}/{row['pixel_total']}"
                )
            for sample in pixel_diffs[:5]:
                print(f"   diff: {sample['source']} -> {sample['status']} {sample.get('diff_pixels','')}")

        (out / f"errors_{dialect}.tsv").write_text("\n".join(error_rows) + ("\n" if error_rows else ""))
    report_path = out / "report.json"
    report_path.write_text(json.dumps(report, indent=2))
    print(f"\nreport: {report_path}")
    required_fields = [
        "layout_plugin",
        "layout_status",
        "layout_invariant",
        "style_resolver",
        "emitter",
    ]
    observed = {
        dialect: row.get("families", {})
        for dialect, row in report.items()
    }
    dialects = sorted(set(observed) | set(registered))
    unregistered = {}
    unobserved = {}
    incomplete = []
    for dialect in dialects:
        seen = set(observed.get(dialect, {}))
        known = set(registered.get(dialect, {}))
        missing = sorted(seen - known)
        if missing:
            unregistered[dialect] = missing
        extra = sorted(known - seen) if observed.get(dialect) else []
        if extra:
            unobserved[dialect] = extra
        for family, capability in sorted(registered.get(dialect, {}).items()):
            for field in required_fields:
                if not capability.get(field):
                    incomplete.append({
                        "dialect": dialect,
                        "family": family,
                        "field": field,
                    })
    capabilities = {
        "schema": 1,
        "registered": registered,
        "observed": observed,
        "unregistered": unregistered,
        "unobserved": unobserved,
        "incomplete": incomplete,
    }
    capabilities_path = out / "capabilities.json"
    capabilities_path.write_text(json.dumps(capabilities, indent=2))
    print(f"capabilities: {capabilities_path}")
    if unregistered:
        print(f"unregistered scene families: {unregistered}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
