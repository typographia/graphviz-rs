#!/usr/bin/env python3
"""Regenerate tools/layout-oracle/goldens from the pinned reference oracles.

D2-backed families use the Go harness (see build_d2_harness.sh; D2_REF env).
ELK families use elkjs 0.12.0; dagre uses @dagrejs/dagre 3.1.1 (see node/).
The checked-in goldens let the CI gate compare without network or Node/Go.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixtures", default=str(ROOT / "fixtures"))
    ap.add_argument("--goldens", default=str(ROOT / "goldens"))
    ap.add_argument("--d2-harness", default=os.environ.get("D2_HARNESS_BIN", str(ROOT / ".cache" / "d2-harness")))
    ap.add_argument("--filter", default="")
    ap.add_argument("--keep", action="store_true", help="keep goldens not matching current fixtures")
    args = ap.parse_args()
    fixtures_dir = Path(args.fixtures)
    goldens_dir = Path(args.goldens)
    goldens_dir.mkdir(parents=True, exist_ok=True)
    node_dir = ROOT / "scripts"
    fixtures = sorted(fixtures_dir.glob("*.json"))
    written = set()
    counts = {}
    for fp in fixtures:
        fx = json.loads(fp.read_text())
        fid = fx["id"]
        if args.filter and args.filter not in fid:
            continue
        tool = (fx.get("oracle") or {}).get("tool", "")
        out_path = goldens_dir / f"{fid}.json"
        if tool in ("d2-go-harness", "d2"):
            if not Path(args.d2_harness).exists():
                sys.exit(f"d2 harness missing: {args.d2_harness} (run scripts/build_d2_harness.sh)")
            proc = subprocess.run([args.d2_harness, "--fixture", str(fp)], capture_output=True, text=True)
        elif tool == "elkjs":
            proc = subprocess.run(["node", str(node_dir / "elk_oracle.js"), str(fp)], capture_output=True, text=True)
        elif tool == "dagre":
            proc = subprocess.run(["node", str(node_dir / "dagre_oracle.js"), str(fp)], capture_output=True, text=True)
        else:
            sys.exit(f"unknown oracle tool {tool!r} for {fid}")
        if proc.returncode != 0:
            sys.exit(f"oracle failed for {fid}: {proc.stderr.strip()}")
        # Validate and pretty-normalize the JSON; deterministic key order is
        # already emitted by the scripts/harness.
        obj = json.loads(proc.stdout)
        if obj.get("fixture") != fid:
            sys.exit(f"oracle fixture id mismatch for {fid}: {obj.get('fixture')!r}")
        out_path.write_text(json.dumps(obj, indent=2) + "\n")
        written.add(f"{fid}.json")
        counts[fx.get("family", "?")] = counts.get(fx.get("family", "?"), 0) + 1
        print(f"golden {fid} <- {tool}", file=sys.stderr)
    if not args.keep:
        for old in goldens_dir.glob("*.json"):
            if old.name not in written:
                old.unlink()
    print(f"wrote {len(written)} goldens: " + ", ".join(f"{k}={v}" for k, v in sorted(counts.items())))


if __name__ == "__main__":
    main()
