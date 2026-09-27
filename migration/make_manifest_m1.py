#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
r"""Build migration/manifest.tsv for M1 — adapted from the code-migration
kit's scripts/make_manifest.py. Deltas from the kit script (documented per
RULEBOOK §0 posture: the kit is the shape, the deltas are written down):

1. M1 scope filter: only lib/dotgen/*.c and lib/pack/*.c are units (18
   expected). Headers (dot.h, dotprocs.h, aspect.h, pack/*.h) are NOT units —
   their content maps into the module files per design §4, and the kit's
   target==source refusal would otherwise fire on them.
2. Substitutions are SUFFIX-ANCHORED (applied only when the current target
   ends with OLD, whole-path component for directory prefixes) instead of
   blanket str.replace — a file named like `abc.c` must not become `abcrs.c`.
   Still deterministic, still refusing when a source survives unchanged.

Output contract is the kit's: TSV `source\ttarget` + header, batch order
preserved (dependencies first), refuses on unapplied substitutions.

Usage:
  python3 migration/make_manifest_m1.py \
      --order migration/depmap/order.txt --out migration/manifest.tsv
"""

import argparse
import re
import sys
from pathlib import Path

# M1 port surface: deterministic, committed, no judgment at manifest time.
SCOPE = re.compile(r"^(dotgen|pack)/[^/]+\.c$")

# Design doc §4 naming (2026-09-27-m1-dot-engine-design.md). Order matters:
# the pack rule must run before .c→.rs (it does — subs apply in list order;
# both are prefix-dir rules anchored at the source root).
SUBS = [
    ("dotgen/", "graphviz/src/layout/dot/"),
    ("pack/", "graphviz/src/layout/support/pack/"),
    (".c", ".rs"),
]


def derive_target(source: str) -> str:
    target = source
    for old, new in SUBS:
        if old.endswith("/"):
            # directory prefix: whole-component match at start of the path
            if target.startswith(old):
                target = new + target[len(old):]
        elif target.endswith(old):
            target = target[: -len(old)] + new
    return target


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--order", required=True, type=Path,
                    help="depmap order.txt (batches of source paths, deps first)")
    ap.add_argument("--out", required=True, type=Path,
                    help="manifest TSV to write (header: source\\ttarget)")
    args = ap.parse_args()

    rows = []
    for line in args.order.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        for source in line.split("\t"):
            if not source:
                continue
            if not SCOPE.match(source):
                continue
            target = derive_target(source)
            if target == source:
                print(f"ERROR: derived target equals source for {source!r} — "
                      "the substitutions didn't apply. Refusing to write a "
                      "manifest whose targets point back at the sources.",
                      file=sys.stderr)
                sys.exit(1)
            if not target.endswith(".rs"):
                print(f"ERROR: derived target {target!r} is not a .rs unit",
                      file=sys.stderr)
                sys.exit(1)
            rows.append((source, target))

    args.out.parent.mkdir(parents=True, exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write("source\ttarget\n")
        for source, target in rows:
            f.write(f"{source}\t{target}\n")
    print(f"wrote {args.out}: {len(rows)} units")
    if len(rows) != 18:
        print(f"WARN: expected 18 M1 units (16 dotgen + 2 pack .c), got {len(rows)} — "
              "scope filter or oracle drifted; investigate before queueing",
              file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
