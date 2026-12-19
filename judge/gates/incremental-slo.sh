#!/usr/bin/env bash
# T-094 incremental SLO gate.
#
# Runs the deterministic 1k-node continuous-edit benchmark
# (crates/drawing-ir/examples/incremental_slo.rs) in release mode and checks:
#   1. single-node edit + invalidation judgement < 1 ms (SC-A6 hard bound),
#   2. a no-change revision causes zero invalidations and zero recomputes,
#   3. threshold regeneration produces exactly the one-shot container bytes,
#   4. every appended revision leaves earlier chunks byte-for-byte unchanged,
#   5. total / max latencies stay within a generous multiple of the committed
#      baseline (incremental-slo-baseline.json) to absorb CI noise.
#
# The workload is fixed-seed deterministic; only timings are host-dependent.
#
# Usage:
#   bash judge/gates/incremental-slo.sh
#   bash judge/gates/incremental-slo.sh --rounds 5
#   bash judge/gates/incremental-slo.sh --update-baseline
#   bash judge/gates/incremental-slo.sh --skip-build
#
# Environment:
#   INCREMENTAL_SLO_ROUNDS  timed rounds (default 3)
#   TASKSET_CORES           core list for taskset (default 2,3; empty unpinned)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
BASELINE="$ROOT/incremental-slo-baseline.json"
ROUNDS="${INCREMENTAL_SLO_ROUNDS:-3}"
CORES="${TASKSET_CORES-2,3}"
UPDATE=0
SKIP_BUILD=0
REPORT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --update-baseline) UPDATE=1; shift ;;
    --baseline) BASELINE="$2"; shift 2 ;;
    --rounds) ROUNDS="$2"; shift 2 ;;
    --report) REPORT="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h|--help) sed -n '2,26p' "$0"; exit 0 ;;
    *) echo "incremental-slo: unknown argument $1" >&2; exit 2 ;;
  esac
done

[ "$ROUNDS" -ge 1 ] || { echo "incremental-slo: --rounds must be >= 1" >&2; exit 2; }
command -v cargo >/dev/null || { echo "ERROR: cargo not found" >&2; exit 1; }

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET_DIR/release/examples/incremental_slo"
if [ "$SKIP_BUILD" = 0 ]; then
  echo "=== incremental-slo: building release benchmark"
  cargo build --release -q -p drawing-ir --example incremental_slo
fi
[ -x "$BIN" ] || { echo "ERROR: missing binary $BIN (run without --skip-build)" >&2; exit 1; }

USE_TASKSET=()
if [ -n "$CORES" ] && command -v taskset >/dev/null; then
  if taskset -c "$CORES" true >/dev/null 2>&1; then
    USE_TASKSET=(taskset -c "$CORES")
  else
    echo "incremental-slo: taskset cores '$CORES' unavailable; running unpinned" >&2
    CORES=""
  fi
else
  CORES=""
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/incremental-slo.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
echo "=== incremental-slo: rounds=$ROUNDS cores=${CORES:-unpinned}"
for ((i = 1; i <= ROUNDS; i++)); do
  "${USE_TASKSET[@]}" "$BIN" > "$TMP/round-$i.json"
done

python3 - "$BASELINE" "$UPDATE" "$ROUNDS" "$CORES" "$REPORT" "$TMP" <<'PY'
import json
import os
import sys
import tempfile

baseline_path, update, rounds, cores, report_path, tmp = sys.argv[1:]
update = update == "1"
rounds = int(rounds)
reports = []
for i in range(1, rounds + 1):
    with open(os.path.join(tmp, f"round-{i}.json"), "r", encoding="utf-8") as fh:
        reports.append(json.load(fh))

with open(baseline_path, "r", encoding="utf-8") as fh:
    baseline = json.load(fh)
base = baseline["measured"]

stat_keys = [
    "edit_ns",
    "apply_ns",
    "invalidation_ns",
    "revision_latency_ns",
    "appended_bytes",
    "regeneration_ns",
]
stat_fields = ["min", "median", "p95", "max"]

merged = {}
for key in stat_keys:
    merged[key] = {
        field: min(r[key][field] for r in reports) for field in stat_fields
    }
for key in ["node_count", "revisions", "regenerations", "total_appended_bytes", "live_bytes"]:
    values = {r[key] for r in reports}
    if len(values) != 1:
        print(f"incremental-slo: FAIL: nondeterministic {key}: {sorted(values)}", file=sys.stderr)
        sys.exit(1)
    merged[key] = values.pop()
merged["regenerate_factor"] = reports[0]["regenerate_factor"]
if abs(merged["regenerate_factor"] - baseline["threshold_value"]) > 1e-9:
    print(
        f"incremental-slo: FAIL: default factor {merged['regenerate_factor']} != "
        f"baseline {baseline['threshold_value']}",
        file=sys.stderr,
    )
    sys.exit(1)
merged["total_regeneration_ns"] = min(r["total_regeneration_ns"] for r in reports)
merged["no_change_recomputations"] = max(r["no_change_recomputations"] for r in reports)
merged["no_change_invalidations"] = max(r["no_change_invalidations"] for r in reports)
merged["old_chunks_never_rewritten"] = all(r["old_chunks_never_rewritten"] for r in reports)
merged["regeneration_matches_one_shot"] = all(
    r["regeneration_matches_one_shot"] for r in reports
)

if update:
    baseline["measured"] = merged
    baseline["rounds"] = rounds
    baseline["taskset_cores"] = cores
    with open(baseline_path, "w", encoding="utf-8") as fh:
        json.dump(baseline, fh, indent=2)
        fh.write("\n")
    print(f"incremental-slo: updated baseline {baseline_path}")
    sys.exit(0)

failures = []
for key in ["node_count", "revisions", "regenerations", "total_appended_bytes", "live_bytes"]:
    if merged[key] != base[key]:
        failures.append(f"{key} {merged[key]} != baseline {base[key]}")
if merged["appended_bytes"] != base["appended_bytes"]:
    failures.append(
        f"appended_bytes {merged['appended_bytes']} != baseline {base['appended_bytes']}"
    )

if not merged["old_chunks_never_rewritten"]:
    failures.append("a revision rewrote an existing chunk")
if not merged["regeneration_matches_one_shot"]:
    failures.append("threshold regeneration does not equal the one-shot container")
if merged["no_change_recomputations"] != 0:
    failures.append("no-change revision recomputed an analysis")
if merged["no_change_invalidations"] != 0:
    failures.append("no-change revision invalidated an analysis")

slo_limit = int(baseline["slo_limit_ns"])
edit_invalidation_median = merged["edit_ns"]["median"] + merged["invalidation_ns"]["median"]
edit_invalidation_p95 = merged["edit_ns"]["p95"] + merged["invalidation_ns"]["p95"]
if edit_invalidation_median > slo_limit:
    failures.append(
        f"edit+invalidation median {edit_invalidation_median} ns > {slo_limit} ns"
    )
if edit_invalidation_p95 > slo_limit:
    failures.append(
        f"edit+invalidation p95 {edit_invalidation_p95} ns > {slo_limit} ns"
    )

tol = baseline["tolerance"]
checks = [
    (
        "total regeneration",
        merged["total_regeneration_ns"],
        base["total_regeneration_ns"],
        tol["total_regeneration"],
    ),
    (
        "revision latency p95",
        merged["revision_latency_ns"]["p95"],
        base["revision_latency_ns"]["p95"],
        tol["revision_latency_p95"],
    ),
    (
        "revision latency max",
        merged["revision_latency_ns"]["max"],
        base["revision_latency_ns"]["max"],
        tol["revision_latency_max"],
    ),
    (
        "regeneration max",
        merged["regeneration_ns"]["max"],
        base["regeneration_ns"]["max"],
        tol["regeneration_max"],
    ),
    (
        "invalidation p95",
        merged["invalidation_ns"]["p95"],
        base["invalidation_ns"]["p95"],
        tol["invalidation_p95"],
    ),
    (
        "apply p95",
        merged["apply_ns"]["p95"],
        base["apply_ns"]["p95"],
        tol["apply_p95"],
    ),
]
for name, actual, recorded, factor in checks:
    allowed = recorded * factor
    status = "ok" if actual <= allowed else "FAIL"
    print(
        f"  {name:<22} {actual:>12.0f} ns  (baseline {recorded:.0f}, allowed {allowed:.0f}, x{factor:g}) {status}"
    )
    if actual > allowed:
        failures.append(f"{name} {actual:.0f} ns > allowed {allowed:.0f} ns")

print(
    f"  edit+invalidation      median {edit_invalidation_median:.0f} ns, "
    f"p95 {edit_invalidation_p95:.0f} ns  (SLO <= {slo_limit} ns)"
)
print(
    f"  content                live={merged['live_bytes']} B, "
    f"appended/rev={merged['appended_bytes']['median']} B, "
    f"regenerations={merged['regenerations']}"
)

if report_path:
    with open(report_path, "w", encoding="utf-8") as fh:
        fh.write("# incremental-slo report\n\n")
        fh.write(f"- rounds: {rounds}, cores: {cores or 'unpinned'}\n")
        fh.write(f"- factor: {merged['regenerate_factor']} (appended/live)\n")
        fh.write(f"- edit+invalidation median: {edit_invalidation_median:.0f} ns\n")
        fh.write(f"- edit+invalidation p95: {edit_invalidation_p95:.0f} ns\n")
        fh.write(f"- total regeneration: {merged['total_regeneration_ns']} ns\n")
        fh.write("\n```json\n")
        fh.write(json.dumps(merged, indent=2))
        fh.write("\n```\n")

if failures:
    for msg in failures:
        print(f"incremental-slo: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)
print("incremental-slo: ok")
PY
