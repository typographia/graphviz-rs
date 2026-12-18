#!/usr/bin/env bash
# Layout oracle gate: builds the fixture dump example with all opt-in layout
# engines, runs every normalized fixture through graphviz-rs, checks
# determinism on a representative subset, then runs strict structural checks
# plus reference-golden comparisons against tools/layout-oracle/goldens with
# the documented tolerance / known-gap manifest.
#
# Options:
#   --report FILE          markdown report path (default target/layout-oracle/report.md)
#   --update-known-gaps    refresh recorded baseline metrics for known gaps
#   --record-gap ID --reason TEXT  add/update one known-gap baseline explicitly
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
REPORT="$ROOT/target/layout-oracle/report.md"
UPDATE=""
RECORD=""
REASON=""
while [ $# -gt 0 ]; do
  case "$1" in
    --report) REPORT="$2"; shift 2 ;;
    --update-known-gaps) UPDATE=1; shift ;;
    --record-gap) RECORD="$2"; shift 2 ;;
    --reason) REASON="$2"; shift 2 ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "layout-oracle: unknown argument $1" >&2; exit 2 ;;
  esac
done
FEATURES="core,layout-dot,layout-neato,layout-fdp,layout-sfdp,layout-twopi,layout-circo,layout-osage,layout-patchwork,layout-force,layout-tree,layout-structured,layout-layered,layout-elk-layered,layout-dagre,layout-elk-pack,layout-elk-graph,layout-tala,layout-sequence2,layout-d2-ports,layout-near,layout-stress-extra,layout-tree-extra,layout-treemap-extra,layout-fm3"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
ART="$TARGET_DIR/layout-oracle"
CAND="$ART/candidates"
rm -rf "$CAND"
mkdir -p "$CAND" "$(dirname "$REPORT")"
cargo build -q -p graphviz-rs --no-default-features --features "$FEATURES" --example layout_dump
BIN="$TARGET_DIR/debug/examples/layout_dump"
fail=0
count=0
for f in tools/layout-oracle/fixtures/*.json; do
  id="$(basename "$f" .json)"
  count=$((count + 1))
  if ! "$BIN" "$f" > "$CAND/$id.json" 2> "$CAND/$id.err"; then
    echo "layout-oracle: layout_dump failed for $id: $(head -c 240 "$CAND/$id.err")" >&2
    rm -f "$CAND/$id.json"
    fail=1
  fi
done
# Determinism smoke check: identical input must produce byte-identical JSON.
for id in tala_01_chain elk_layered_01_chain dagre_01_chain_tb d2_grid_03_2x2 d2_sequence2_01_two_sync d2_ports_01_single_right near_01_top_center; do
  f="tools/layout-oracle/fixtures/$id.json"
  if [ -f "$CAND/$id.json" ]; then
    "$BIN" "$f" > "$CAND/$id.det.json" 2>/dev/null || true
    if ! cmp -s "$CAND/$id.json" "$CAND/$id.det.json"; then
      echo "layout-oracle: non-deterministic layout JSON for $id" >&2
      fail=1
    fi
    rm -f "$CAND/$id.det.json"
  fi
done
ARGS=(--fixtures tools/layout-oracle/fixtures --candidate-dir "$CAND" --goldens tools/layout-oracle/goldens --known-gaps tools/layout-oracle/known-gaps.json --report "$REPORT")
if [ -n "$UPDATE" ]; then ARGS+=(--update-known-gaps); fi
if [ -n "$RECORD" ]; then ARGS+=(--record-gap "$RECORD" --reason "$REASON"); fi
if ! python3 tools/layout-oracle/compare.py "${ARGS[@]}"; then fail=1; fi
# SVG snapshot regression coverage (G-ORACLE-02): TALA labels, containers,
# table/sql/class shapes, icon placeholders and tween frames.
if ! cargo test -q -p graphviz-rs --no-default-features --features "$FEATURES" --test svg_snapshots; then
  fail=1
fi
echo "layout-oracle: checked $count fixtures; report: $REPORT"
exit "$fail"
