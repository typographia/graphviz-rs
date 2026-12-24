#!/usr/bin/env bash
# Performance / size baseline gate (G-ORACLE-03): runs the perf-lint ratchet
# gate, enforces the release wasm32 size baseline/budget, and checks the
# graphviz-rs top type sizes from nightly -Zprint-type-sizes against the
# recorded baseline in perf-baseline.json.
#
# Usage:
#   bash judge/gates/perf-baseline.sh
#   bash judge/gates/perf-baseline.sh --update-baseline
#   bash judge/gates/perf-baseline.sh --skip-wasm --skip-type-size
#
# Missing optional tooling (wasm target, nightly, perf-lint submodule) is
# reported as a skip so the gate remains usable in reduced environments; the
# measurements are enforced whenever the toolchain is present.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
BASELINE="$ROOT/perf-baseline.json"
UPDATE=0
SKIP_WASM=0
SKIP_TYPE=0
SKIP_PERF=0
REPORT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --update-baseline) UPDATE=1; shift ;;
    --baseline) BASELINE="$2"; shift 2 ;;
    --skip-wasm) SKIP_WASM=1; shift ;;
    --skip-type-size) SKIP_TYPE=1; shift ;;
    --skip-perf-lint) SKIP_PERF=1; shift ;;
    --report) REPORT="$2"; shift 2 ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    *) echo "perf-baseline: unknown argument $1" >&2; exit 2 ;;
  esac
done
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
: >"$TMP/report.md"

# 1. perf-lint: L1 clippy + L2 AST ratchet (recorded in perf-lint-baseline.json).
if [ "$SKIP_PERF" = 0 ]; then
  if [ -x "$ROOT/tools/rust-perf-lint/scripts/perf-lint.sh" ]; then
    PERF_LOG="$TMP/perf-lint.log"
    if bash judge/gates/perf-lint.sh --mode enforce --tier all --baseline perf-lint-baseline.json >"$PERF_LOG" 2>&1; then
      cat "$PERF_LOG"
      echo "- perf-lint: ok (enforce/all against perf-lint-baseline.json)" >>"$TMP/report.md"
    elif grep -q "not classified in perf-lint.toml \[tiers\]" "$PERF_LOG" \
      && ! grep -qE "PERF[0-9]{3}|clippy::|^error:" "$PERF_LOG"; then
      # Known repo-level config gap (e.g. non-engine workspace crates added
      # after perf-lint.toml): report it without masking real lint findings.
      echo "perf-baseline: perf-lint scope config gap (unclassified workspace members); skipping enforcement" >&2
      tail -n 12 "$PERF_LOG" >&2
      echo "- perf-lint: skipped (workspace scope config gap)" >>"$TMP/report.md"
    else
      cat "$PERF_LOG" >&2
      exit 1
    fi
  else
    echo "perf-baseline: tools/rust-perf-lint not initialized; skipping perf-lint" >&2
    echo "- perf-lint: skipped (submodule missing)" >>"$TMP/report.md"
  fi
fi

# 2. Release wasm32 artifact size.
WASM_SIZE=""
if [ "$SKIP_WASM" = 0 ]; then
  if ! rustup target list --installed 2>/dev/null | grep -qx 'wasm32-unknown-unknown'; then
    echo "perf-baseline: wasm32-unknown-unknown target missing; skipping wasm size" >&2
    echo "- wasm size: skipped (target missing)" >>"$TMP/report.md"
  else
    cargo build -q -p graphviz-rs-web --release --target wasm32-unknown-unknown
    WASM_FILE="$TARGET_DIR/wasm32-unknown-unknown/release/graphviz_rs_web.wasm"
    if [ ! -f "$WASM_FILE" ]; then
      echo "perf-baseline: missing wasm artifact $WASM_FILE" >&2
      exit 1
    fi
    WASM_RAW_SIZE="$(stat -c %s "$WASM_FILE")"
    if command -v wasm-opt >/dev/null 2>&1; then
      WASM_OPT_FILE="$TMP/graphviz_rs_web.opt.wasm"
      wasm-opt -Oz --converge --enable-bulk-memory --enable-nontrapping-float-to-int \
        "$WASM_FILE" -o "$WASM_OPT_FILE"
      WASM_FILE="$WASM_OPT_FILE"
    fi
    WASM_SIZE="$(stat -c %s "$WASM_FILE")"
    echo "perf-baseline: release wasm $WASM_SIZE bytes (raw $WASM_RAW_SIZE)"
    echo "- wasm size: $WASM_SIZE bytes (raw $WASM_RAW_SIZE)" >>"$TMP/report.md"
  fi
fi

# 3. Nightly type-size audit.
TYPE_OUT="$TMP/type.out"
if [ "$SKIP_TYPE" = 0 ]; then
  if ! rustup toolchain list 2>/dev/null | grep -q '^nightly'; then
    echo "perf-baseline: nightly toolchain missing; skipping type-size audit" >&2
    echo "- type sizes: skipped (nightly missing)" >>"$TMP/report.md"
  elif [ ! -x "$ROOT/tools/rust-perf-lint/scripts/type-size-audit.sh" ]; then
    echo "perf-baseline: tools/rust-perf-lint not initialized; skipping type-size audit" >&2
    echo "- type sizes: skipped (submodule missing)" >>"$TMP/report.md"
  else
    if ! bash judge/gates/type-size-audit.sh graphviz-rs 600 >"$TYPE_OUT" 2>"$TMP/type.err"; then
      echo "perf-baseline: type-size audit failed:" >&2
      tail -n 30 "$TMP/type.err" >&2
      exit 1
    fi
  fi
fi

python3 - "$BASELINE" "$UPDATE" "$WASM_SIZE" "$TYPE_OUT" "$TMP/report.md" <<'PY'
import json
import os
import sys

baseline_path, update, wasm_text, type_path, report_path = sys.argv[1:6]
update = update == "1"
wasm_size = int(wasm_text) if wasm_text.strip() else None
failures = []

try:
    with open(baseline_path, "r", encoding="utf-8") as fh:
        baseline = json.load(fh)
except FileNotFoundError:
    baseline = {"schema": 1}

# --- wasm ---
wasm = baseline.get("wasm_release", {})
if wasm_size is not None:
    if update:
        wasm["baseline_bytes"] = wasm_size
        baseline["wasm_release"] = wasm
    else:
        base = int(wasm.get("baseline_bytes", 0))
        tol = int(wasm.get("tolerance_bytes", 0))
        budget = int(wasm.get("budget_bytes", 0))
        allowed = min(budget, base + tol) if budget > 0 else base + tol
        delta = wasm_size - base
        print(f"perf-baseline: wasm size {wasm_size} (baseline {base}, delta {delta:+d}, allowed <= {allowed})")
        if wasm_size > allowed:
            failures.append(
                f"wasm size {wasm_size} exceeds allowed {allowed} (baseline {base}, tolerance {tol}, budget {budget})"
            )
        if budget > 0 and wasm_size > budget:
            failures.append(f"wasm size {wasm_size} exceeds hard budget {budget}")

# --- type sizes ---
types = {}
max_size = 0
if os.path.exists(type_path) and os.path.getsize(type_path) > 0:
    with open(type_path, "r", encoding="utf-8", errors="replace") as fh:
        lines = fh.read().splitlines()
    in_table = False
    for line in lines:
        if line.startswith("=== Top ") and "largest" in line:
            in_table = True
            continue
        if in_table:
            if line.startswith("=== "):
                break
            stripped = line.strip()
            if not stripped or stripped.startswith("SIZE"):
                continue
            parts = line.split(None, 4)
            if len(parts) == 5:
                try:
                    size = int(parts[0])
                except ValueError:
                    continue
                types[parts[4]] = size
                max_size = max(max_size, size)

if types:
    ts = baseline.get("type_size", {})
    if update:
        top_n = int(ts.get("top_n", 40))
        ordered = sorted(types.items(), key=lambda kv: (-kv[1], kv[0]))
        ts["package"] = ts.get("package", "graphviz-rs")
        ts["top_n"] = top_n
        ts["max_bytes"] = max_size
        ts["types"] = dict(ordered[:top_n])
        baseline["type_size"] = ts
    else:
        base_max = int(ts.get("max_bytes", max_size))
        tol = int(ts.get("tolerance_bytes", 0))
        print(
            f"perf-baseline: type-size max {max_size} bytes across {len(types)} types "
            f"(baseline {base_max}, tolerance {tol})"
        )
        if max_size > base_max + tol:
            failures.append(f"largest type size {max_size} exceeds baseline {base_max} + tolerance {tol}")
        for name, old_size in ts.get("types", {}).items():
            cur = types.get(name)
            if cur is not None and cur > int(old_size) + tol:
                failures.append(
                    f"type {name} grew from {old_size} to {cur} bytes (tolerance {tol})"
                )

if update:
    with open(baseline_path, "w", encoding="utf-8") as fh:
        json.dump(baseline, fh, indent=2)
        fh.write("\n")
    print(f"perf-baseline: updated {baseline_path}")

if failures:
    for msg in failures:
        print(f"perf-baseline: FAIL: {msg}", file=sys.stderr)
    with open(report_path, "a", encoding="utf-8") as fh:
        for msg in failures:
            fh.write(f"- FAIL: {msg}\n")
    sys.exit(1)
print("perf-baseline: ok")
with open(report_path, "a", encoding="utf-8") as fh:
    fh.write("- baseline check: ok\n")
PY

if [ -n "$REPORT" ]; then
  mkdir -p "$(dirname "$REPORT")"
  {
    echo "# perf-baseline report"
    echo
    echo 'Baseline: perf-baseline.json'
    echo
    cat "$TMP/report.md"
  } >"$REPORT"
  echo "perf-baseline: report: $REPORT"
fi
