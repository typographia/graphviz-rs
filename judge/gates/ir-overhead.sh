#!/usr/bin/env bash
# T-120 IR overhead + container budget gate.
#
# Measures the default `dot -Tsvg` render path against the direct rich-render
# path with the `ir-stats` instrumentation (phase timers + counting allocator),
# and the chunk container encode/decode/size budgets for the wideflat-m
# text/layout/draw modules.  Uses the `perf` profile and min-of-N.
#
# Absolute targets (GOAL.md SC-A1 / SC-A12):
#   - IR-related time <= 5% of the end-to-end default path,
#   - allocations <= 1.1x the direct rich path,
#   - container encode <= 20 ms, decode (wrap + index) <= 10 ms,
#   - container bytes <= 0.95x independently measured legacy bitcode
#     (T-016 narrowed the obsolete 1/3 target: the legacy bitstream encoder is
#      preserved in examples/legacy_codecs/bitcode.rs; the container measures
#      0.77-0.94x of it on wideflat-m text/layout/draw),
#   - every corpus module container round-trips,
#   - an incremental revision never rewrites existing chunks.
#
# Current status: until T-003 (vertical slice) and T-016/T-021 (container
# record layout) land, the absolute time/allocation/size targets are NOT met.
# This gate therefore reports every miss explicitly and enforces a RATCHET
# against the committed ir-overhead-baseline.json (no regressions), while
# hard-failing the functional invariants: corpus round-trip and append-only
# incrementality.  `--strict-targets` turns the unmet absolute budgets into
# hard failures (used once the target work lands); `--update-baseline`
# re-records the ratchet.
#
# Usage:
#   bash judge/gates/ir-overhead.sh                    # ratchet check
#   bash judge/gates/ir-overhead.sh --strict-targets   # absolute budgets too
#   bash judge/gates/ir-overhead.sh --update-baseline
#   bash judge/gates/ir-overhead.sh --skip-build
#   bash judge/gates/ir-overhead.sh --rounds 5 --report out.md
#
# Environment:
#   TASKSET_CORES     core list for taskset (default 2,3; empty disables pinning)
#   IR_OVERHEAD_ROUNDS timed rounds per file/module (default 3)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
BASELINE="$ROOT/ir-overhead-baseline.json"
CORPUS="$ROOT/cross-validate/corpus-perf"
UPDATE=0
SKIP_BUILD=0
STRICT=0
REPORT=""
ROUNDS="${IR_OVERHEAD_ROUNDS:-3}"
CORES="${TASKSET_CORES-2,3}"
while [ $# -gt 0 ]; do
  case "$1" in
    --update-baseline) UPDATE=1; shift ;;
    --baseline) BASELINE="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --strict-targets) STRICT=1; shift ;;
    --rounds) ROUNDS="$2"; shift 2 ;;
    --report) REPORT="$2"; shift 2 ;;
    -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
    *) echo "ir-overhead: unknown argument $1" >&2; exit 2 ;;
  esac
done

[ "$ROUNDS" -ge 1 ] || { echo "ir-overhead: --rounds must be >= 1" >&2; exit 2; }
command -v cargo >/dev/null || { echo "ERROR: cargo not found" >&2; exit 1; }
compgen -G "$CORPUS/*.gv" >/dev/null || {
  echo "ERROR: no corpus-perf sources under $CORPUS" >&2
  exit 1
}

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET_DIR/perf/examples/ir_overhead"
if [ "$SKIP_BUILD" = 0 ]; then
  echo "=== ir-overhead: building target/perf/examples/ir_overhead (ir-stats)"
  cargo build --profile perf -p graphviz-rs --features ir-stats --example ir_overhead \
    --quiet 2>&1 | grep -v 'Compiling' || true
fi
[ -x "$BIN" ] || { echo "ERROR: missing binary $BIN (run without --skip-build)" >&2; exit 1; }

USE_TASKSET=()
if [ -n "$CORES" ] && command -v taskset >/dev/null; then
  if taskset -c "$CORES" true >/dev/null 2>&1; then
    USE_TASKSET=(taskset -c "$CORES")
  else
    echo "ir-overhead: taskset cores '$CORES' unavailable; running unpinned" >&2
    CORES=""
  fi
else
  CORES=""
fi

STAMP="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/ir-overhead.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
echo "=== ir-overhead: corpus=$CORPUS rounds=$ROUNDS cores=${CORES:-unpinned}"
"${USE_TASKSET[@]}" "$BIN" --rounds "$ROUNDS" "$CORPUS"/*.gv > "$TMP/measured.json"

python3 - "$BASELINE" "$UPDATE" "$STRICT" "$ROUNDS" "$CORES" "$STAMP" \
  "$TMP/measured.json" "$REPORT" <<'PY'
import json
import sys

(
    baseline_path,
    update,
    strict,
    rounds,
    cores,
    stamp,
    measured_path,
    report_path,
) = sys.argv[1:]
update = update == "1"
strict = strict == "1"
rounds = int(rounds)

with open(measured_path, "r", encoding="utf-8") as fh:
    measured = json.load(fh)

targets = {
    "ir_ratio": 0.05,
    "alloc_ratio": 1.10,
    "encode_ms": 20.0,
    "decode_ms": 10.0,
    "size_ratio": 0.95,
}
# Ratchet tolerances absorb host/scheduler noise.  Allocation counts and
# container sizes are deterministic, so their tolerances are tight.
tolerance = {
    "ir_ratio": 1.50,
    "alloc_ratio": 1.02,
    "encode_ms": 2.00,
    "decode_ms": 2.00,
    "size_ratio": 1.02,
}

failures = []
target_misses = []
notes = []

total = measured["total"]
ir_ratio = total["ir_ratio"]
alloc_ratio = total["alloc_ratio"]

print(
    f"ir-overhead: TOTAL default {total['total_ms']:.1f} ms, "
    f"IR {total['ir_ms']:.1f} ms -> ratio {ir_ratio * 100:.1f}% "
    f"(SC-A1 target <= {targets['ir_ratio'] * 100:.0f}%)"
)
print(
    f"ir-overhead: TOTAL allocs default {total['alloc_default']} vs direct "
    f"{total['alloc_direct']} -> {alloc_ratio:.3f}x "
    f"(SC-A1 target <= {targets['alloc_ratio']:.2f}x)"
)

for name, row in measured["files"].items():
    print(
        f"  {name:<22} total {row['total_ms']:8.1f} ms  IR {row['ir_ms']:8.1f} ms "
        f"({row['ir_ratio'] * 100:5.1f}%)  alloc {row['alloc_ratio']:.3f}x  "
        f"roundtrip={'ok' if row['roundtrip'] else 'FAIL'}"
    )

if ir_ratio > targets["ir_ratio"]:
    target_misses.append(
        f"SC-A1 IR time ratio {ir_ratio * 100:.1f}% > {targets['ir_ratio'] * 100:.0f}% "
        "(target; T-003 vertical slice pending)"
    )
if alloc_ratio > targets["alloc_ratio"]:
    target_misses.append(
        f"SC-A1 allocation ratio {alloc_ratio:.3f}x > {targets['alloc_ratio']:.2f}x "
        "(target; T-003 vertical slice pending)"
    )

# Functional invariants: hard failures regardless of the baseline.
if not measured.get("corpus_roundtrip", False):
    failures.append("corpus container round-trip failed")
for name, row in measured["files"].items():
    if not row.get("roundtrip", False):
        failures.append(f"{name}: container round-trip failed ({row.get('roundtrip_failed')} module(s))")

incremental = measured.get("incremental", {})
if not incremental.get("checked", False):
    failures.append("incremental append-only check did not run")
elif incremental.get("old_chunks_rewritten", True):
    failures.append("incremental revision rewrote an existing chunk")

container = measured.get("container", {})
modules = container.get("wideflat-m") if isinstance(container, dict) else None
if not isinstance(modules, dict) or not modules:
    notes.append("container budgets skipped: wideflat-m modules unavailable")
    modules = {}

for module_name, row in modules.items():
    print(
        f"  container {module_name:<7} encode {row['encode_ms']:7.2f} ms  "
        f"decode {row['decode_ms']:7.2f} ms  "
        f"size {row['container_bytes']} B / legacy {row['legacy_bitcode_bytes']} B "
        f"({row['size_ratio']:.3f}x, target <= {targets['size_ratio']:.3f}x)  "
        f"roundtrip={'ok' if row['roundtrip'] else 'FAIL'}"
    )
    if not row.get("roundtrip", False):
        failures.append(f"container {module_name}: round-trip failed")
    if row["encode_ms"] > targets["encode_ms"]:
        target_misses.append(
            f"SC-A12 {module_name} encode {row['encode_ms']:.2f} ms > "
            f"{targets['encode_ms']:.0f} ms (target; T-016/T-021 pending)"
        )
    if row["decode_ms"] > targets["decode_ms"]:
        target_misses.append(
            f"SC-A12 {module_name} decode {row['decode_ms']:.2f} ms > "
            f"{targets['decode_ms']:.0f} ms (target; T-016/T-021 pending)"
        )
    if row["legacy_bitcode_bytes"] and row["size_ratio"] > targets["size_ratio"]:
        target_misses.append(
            f"SC-A12 {module_name} size {row['size_ratio']:.3f}x legacy bitcode > "
            f"{targets['size_ratio']:.3f}x (target; T-016)"
        )

if update or not __import__("os").path.exists(baseline_path):
    baseline = {
        "schema": 1,
        "description": (
            "T-120 IR overhead + container budgets: default dot -Tsvg vs direct rich "
            "render (ir-stats phase timers + counting allocator) and wideflat-m chunk "
            "container encode/decode/size vs the independent legacy bitstream encoder. "
            "Ratchet gate; absolute SC-A1/SC-A12 targets "
            "are reported and only enforced with --strict-targets."
        ),
        "method": (
            "target/perf/examples/ir_overhead --rounds N over cross-validate/corpus-perf, "
            "taskset pinned; phase timers exclude the shared rich render"
        ),
        "rounds": rounds,
        "taskset_cores": cores,
        "recorded_at": stamp,
        "absolute_targets": targets,
        "tolerance": tolerance,
        "measured": measured,
    }
    with open(baseline_path, "w", encoding="utf-8") as fh:
        json.dump(baseline, fh, indent=2)
        fh.write("\n")
    print(f"ir-overhead: updated baseline {baseline_path}")
else:
    with open(baseline_path, "r", encoding="utf-8") as fh:
        baseline = json.load(fh)
    old = baseline.get("measured", {})
    old_total = old.get("total", {})
    old_ir = float(old_total.get("ir_ratio", 0.0))
    old_alloc = float(old_total.get("alloc_ratio", 0.0))
    allowed_ir = old_ir * tolerance["ir_ratio"]
    allowed_alloc = old_alloc * tolerance["alloc_ratio"]
    print(
        f"ir-overhead: ratchet TOTAL ir_ratio {ir_ratio:.4f} vs baseline {old_ir:.4f} "
        f"(allowed <= {allowed_ir:.4f})"
    )
    print(
        f"ir-overhead: ratchet TOTAL alloc_ratio {alloc_ratio:.4f} vs baseline "
        f"{old_alloc:.4f} (allowed <= {allowed_alloc:.4f})"
    )
    if old_ir > 0 and ir_ratio > allowed_ir:
        failures.append(
            f"IR ratio regression: {ir_ratio:.4f} > {allowed_ir:.4f} "
            f"(baseline {old_ir:.4f})"
        )
    if old_alloc > 0 and alloc_ratio > allowed_alloc:
        failures.append(
            f"allocation ratio regression: {alloc_ratio:.4f} > {allowed_alloc:.4f} "
            f"(baseline {old_alloc:.4f})"
        )

    old_files = old.get("files", {})
    for name, row in measured["files"].items():
        old_row = old_files.get(name)
        if old_row and old_row.get("total_ms"):
            delta = (row["total_ms"] - old_row["total_ms"]) / old_row["total_ms"] * 100.0
            if delta > 15.0:
                notes.append(
                    f"report-only: {name} total {row['total_ms']:.1f} ms vs "
                    f"{old_row['total_ms']:.1f} ms ({delta:+.1f}%)"
                )

    old_modules = (old.get("container", {}) or {}).get("wideflat-m", {})
    for module_name, row in modules.items():
        old_row = old_modules.get(module_name) if isinstance(old_modules, dict) else None
        if not old_row:
            continue
        for metric in ("encode_ms", "decode_ms", "size_ratio"):
            base_value = float(old_row.get(metric, 0.0))
            if base_value <= 0:
                continue
            allowed = base_value * tolerance[metric]
            print(
                f"ir-overhead: ratchet {module_name}.{metric} {row[metric]:.4f} vs "
                f"baseline {base_value:.4f} (allowed <= {allowed:.4f})"
            )
            if row[metric] > allowed:
                failures.append(
                    f"{module_name}.{metric} regression: {row[metric]:.4f} > {allowed:.4f} "
                    f"(baseline {base_value:.4f})"
                )

if target_misses:
    print("ir-overhead: absolute target status (SC-A1 / SC-A12):")
    for miss in target_misses:
        print(f"  TARGET MISS: {miss}")
    if strict:
        failures.extend(target_misses)
else:
    print("ir-overhead: all absolute SC-A1 / SC-A12 targets met")

for note in notes:
    print(f"ir-overhead: {note}")

if failures:
    for msg in failures:
        print(f"ir-overhead: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)

print("ir-overhead: ok (no regressions; absolute target misses are reported above)"
      if target_misses else "ir-overhead: ok")

if report_path:
    with open(report_path, "w", encoding="utf-8") as fh:
        fh.write("# ir-overhead report\n\n")
        fh.write(f"- recorded_at: {stamp}\n")
        fh.write(f"- rounds: {rounds}, cores: {cores or 'unpinned'}\n")
        fh.write(f"- TOTAL IR ratio: {ir_ratio * 100:.1f}% (target 5%)\n")
        fh.write(f"- TOTAL alloc ratio: {alloc_ratio:.3f}x (target 1.10x)\n\n")
        fh.write("| file | total ms | IR ms | IR ratio | alloc ratio | roundtrip |\n")
        fh.write("|---|---|---|---|---|---|\n")
        for name, row in measured["files"].items():
            fh.write(
                f"| {name} | {row['total_ms']:.1f} | {row['ir_ms']:.1f} | "
                f"{row['ir_ratio'] * 100:.1f}% | {row['alloc_ratio']:.3f}x | "
                f"{'ok' if row['roundtrip'] else 'FAIL'} |\n"
            )
        if modules:
            fh.write("\n| module | encode ms | decode ms | size ratio |\n|---|---|---|---|\n")
            for module_name, row in modules.items():
                fh.write(
                    f"| {module_name} | {row['encode_ms']:.2f} | {row['decode_ms']:.2f} | "
                    f"{row['size_ratio']:.3f}x |\n"
                )
        if target_misses:
            fh.write("\n## Absolute target misses\n\n")
            for miss in target_misses:
                fh.write(f"- {miss}\n")
    print(f"ir-overhead: report: {report_path}")
PY
