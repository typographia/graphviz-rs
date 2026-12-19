#!/usr/bin/env bash
# CPU-time gate (T-001): measures the default `dot -Tsvg` path over the
# cross-validate/corpus-perf sources with the `perf` profile, min-of-N,
# pinned to a fixed core set, and fails when the TOTAL regresses by more than
# 10% against cpu-perf-baseline.json.
#
# Single-file numbers are reported only: under the powersave governor the
# spread between runs reaches ~40%, so only the TOTAL is enforced (the same
# protocol as cross-validate/corpus-perf/BASELINE.md).
#
# Usage:
#   bash judge/gates/cpu-perf.sh                      # check against baseline
#   bash judge/gates/cpu-perf.sh --update-baseline    # (re)record baseline
#   bash judge/gates/cpu-perf.sh --skip-build         # reuse target/perf/dot
#   bash judge/gates/cpu-perf.sh --rounds 3 --report out.md
#
# Environment:
#   TASKSET_CORES   core list for taskset (default 2,3; empty disables pinning)
#   CPU_PERF_ROUNDS timed rounds per file (default 5)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
BASELINE="$ROOT/cpu-perf-baseline.json"
CORPUS="$ROOT/cross-validate/corpus-perf"
UPDATE=0
SKIP_BUILD=0
REPORT=""
ROUNDS="${CPU_PERF_ROUNDS:-5}"
CORES="${TASKSET_CORES-2,3}"
while [ $# -gt 0 ]; do
  case "$1" in
    --update-baseline) UPDATE=1; shift ;;
    --baseline) BASELINE="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --rounds) ROUNDS="$2"; shift 2 ;;
    --report) REPORT="$2"; shift 2 ;;
    -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
    *) echo "cpu-perf: unknown argument $1" >&2; exit 2 ;;
  esac
done

command -v cargo >/dev/null || { echo "ERROR: cargo not found" >&2; exit 1; }
compgen -G "$CORPUS/*.gv" >/dev/null || {
  echo "ERROR: no corpus-perf sources under $CORPUS" >&2
  exit 1
}

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET_DIR/perf/dot"
if [ "$SKIP_BUILD" = 0 ]; then
  echo "=== cpu-perf: building target/perf/dot (profile perf)"
  cargo build --profile perf -p graphviz-rs --quiet 2>&1 | grep -v 'Compiling' || true
fi
[ -x "$BIN" ] || { echo "ERROR: missing binary $BIN (run without --skip-build)" >&2; exit 1; }

# Resolve taskset availability/validity; fall back to unpinned execution.
USE_TASKSET=()
if [ -n "$CORES" ] && command -v taskset >/dev/null; then
  if taskset -c "$CORES" true >/dev/null 2>&1; then
    USE_TASKSET=(taskset -c "$CORES")
  else
    echo "cpu-perf: taskset cores '$CORES' unavailable; running unpinned" >&2
    CORES=""
  fi
else
  CORES=""
fi

run_once() { # $1=file -> milliseconds
  local t0 t1
  t0=$(date +%s.%N)
  "${USE_TASKSET[@]}" "$BIN" -Tsvg -o /dev/null "$1" >/dev/null 2>&1
  t1=$(date +%s.%N)
  awk -v a="$t0" -v b="$t1" 'BEGIN{printf "%.3f", (b-a)*1000}'
}

min_of() {
  local m="$1"; shift
  local x
  for x in "$@"; do
    [ "$(awk -v a="$x" -v b="$m" 'BEGIN{print (a<b)?1:0}')" = "1" ] && m="$x"
  done
  printf '%s' "$m"
}

STAMP="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "=== cpu-perf: corpus=$CORPUS rounds=$ROUNDS cores=${CORES:-unpinned}"
ROWS=()
TOTAL=0
for f in "$CORPUS"/*.gv; do
  base="$(basename "$f" .gv)"
  "${USE_TASKSET[@]}" "$BIN" -Tsvg -o /dev/null "$f" >/dev/null 2>&1 || true
  samples=()
  for ((i = 1; i <= ROUNDS; i++)); do
    samples+=("$(run_once "$f")")
  done
  best="$(min_of "${samples[@]}")"
  TOTAL="$(awk -v s="$TOTAL" -v x="$best" 'BEGIN{printf "%.3f", s+x}')"
  ROWS+=("$base"$'\t'"$best")
  printf '  %-22s %10s ms (min of %s)\n' "$base" "$best" "$ROUNDS"
done
printf '  %-22s %10s ms  <- TOTAL (gate: <= baseline * 1.10)\n' "TOTAL" "$TOTAL"

python3 - "$BASELINE" "$UPDATE" "$ROUNDS" "$CORES" "$STAMP" "$TOTAL" "${ROWS[@]}" "$REPORT" <<'PY'
import json
import os
import sys

baseline_path, update, rounds, cores, stamp, total, *rest = sys.argv[1:]
update = update == "1"
report = rest.pop() if rest and rest[-1].endswith(".md") else ""
pairs = [row for row in rest if row.strip()]
files = {}
for row in pairs:
    name, ms = row.rsplit("\t", 1)
    files[name] = float(ms)
total = float(total)
failures = []
limit = 1.10

try:
    with open(baseline_path, "r", encoding="utf-8") as fh:
        baseline = json.load(fh)
except FileNotFoundError:
    baseline = {"schema": 1}

if update or baseline.get("total_ms") is None:
    baseline = {
        "schema": 1,
        "description": "cpu-perf: default dot -Tsvg wall time over cross-validate/corpus-perf; profile perf, min-of-N, fixed cores. TOTAL regression > 10% fails.",
        "method": "target/perf/dot -Tsvg -o /dev/null, min of rounds, taskset pinned",
        "rounds": int(rounds),
        "taskset_cores": cores,
        "recorded_at": stamp,
        "files": files,
        "total_ms": total,
    }
    with open(baseline_path, "w", encoding="utf-8") as fh:
        json.dump(baseline, fh, indent=2)
        fh.write("\n")
    print(f"cpu-perf: updated baseline {baseline_path}")
else:
    base_total = float(baseline.get("total_ms", 0.0))
    allowed = base_total * limit
    print(
        f"cpu-perf: TOTAL {total:.3f} ms vs baseline {base_total:.3f} ms "
        f"(allowed <= {allowed:.3f}, +{(limit - 1) * 100:.0f}%)"
    )
    base_files = baseline.get("files", {})
    for name, ms in files.items():
        old = base_files.get(name)
        if old and old > 0:
            delta = (ms - old) / old * 100.0
            if delta > 10.0:
                print(f"cpu-perf: report-only: {name} {ms:.3f} ms vs {old:.3f} ms ({delta:+.1f}%)")
    if total > allowed:
        failures.append(
            f"TOTAL {total:.3f} ms exceeds allowed {allowed:.3f} ms (baseline {base_total:.3f} ms)"
        )

if failures:
    for msg in failures:
        print(f"cpu-perf: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)
if not update and baseline.get("total_ms") is not None:
    print("cpu-perf: ok")
if report:
    with open(report, "w", encoding="utf-8") as fh:
        fh.write("# cpu-perf report\n\n")
        fh.write(f"- recorded_at: {stamp}\n")
        fh.write(f"- rounds: {rounds}, cores: {cores or 'unpinned'}\n")
        fh.write(f"- TOTAL: {total:.3f} ms\n\n")
        fh.write("| file | ms (min) |\n|---|---|\n")
        for name, ms in files.items():
            fh.write(f"| {name} | {ms:.3f} |\n")
    print(f"cpu-perf: report: {report}")
PY
