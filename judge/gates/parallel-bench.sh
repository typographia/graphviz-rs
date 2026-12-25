#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

ROUNDS="${PARALLEL_BENCH_ROUNDS:-3}"
THREADS="${PARALLEL_BENCH_THREADS:-4}"
WAIT_SECS="${PARALLEL_BENCH_WAIT:-180}"
SKIP_BUILD=0
REPORT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --rounds) ROUNDS="$2"; shift 2 ;;
    --threads) THREADS="$2"; shift 2 ;;
    --wait) WAIT_SECS="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --report) REPORT="$2"; shift 2 ;;
    -h|--help)
      echo "usage: parallel-bench.sh [--rounds N] [--threads N] [--wait SEC] [--skip-build] [--report FILE]"
      exit 0
      ;;
    *) echo "parallel-bench: unknown argument $1" >&2; exit 2 ;;
  esac
done

if ! grep -qE '^[[:space:]]*datapar[[:space:]]*=' graphviz/Cargo.toml; then
  echo "parallel-bench: skipped (datapar feature not defined)"
  exit 0
fi

read -r CORES ALLOWED <<<"$(python3 - <<'PY'
import os
print(os.cpu_count() or 1, " ".join(map(str, sorted(os.sched_getaffinity(0)))))
PY
)"
if (( THREADS < 4 )); then
  THREADS=4
fi
if (( CORES < THREADS )); then
  echo "parallel-bench: skipped (host exposes ${CORES} cpus, need ${THREADS})"
  exit 0
fi

mapfile -t CPU_ARRAY <<<"${ALLOWED// /$'\n'}"
if (( ${#CPU_ARRAY[@]} < THREADS )); then
  echo "parallel-bench: skipped (affinity exposes ${#CPU_ARRAY[@]} cpus, need ${THREADS})"
  exit 0
fi
PIN_CORES="$(IFS=,; echo "${CPU_ARRAY[*]:0:THREADS}")"
SINGLE_CORE="${CPU_ARRAY[0]}"
USE_TASKSET=0
if command -v taskset >/dev/null 2>&1 && taskset -c "$PIN_CORES" true >/dev/null 2>&1; then
  USE_TASKSET=1
fi

if [ "$SKIP_BUILD" = 0 ]; then
  cargo build -q --profile perf -p graphviz-rs --example datapar_bench \
    --features datapar,layout-tala
fi
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/perf/examples/datapar_bench"
[ -x "$BIN" ] || { echo "parallel-bench: missing $BIN" >&2; exit 1; }

load_ok() {
  python3 - "$CORES" "$THREADS" "$WAIT_SECS" <<'PY'
import sys, time
cores, threads, wait_s = map(int, sys.argv[1:4])
threshold = max(0.0, cores - threads)
deadline = time.time() + wait_s
while True:
    with open("/proc/loadavg", encoding="utf-8") as fh:
        load1 = float(fh.read().split()[0])
    if load1 <= threshold:
        print(f"{load1:.2f}")
        sys.exit(0)
    if time.time() >= deadline:
        print(f"{load1:.2f}", file=sys.stderr)
        sys.exit(1)
    time.sleep(1.0)
PY
}

if ! LOAD_NOW="$(load_ok 2>/dev/null)"; then
  echo "parallel-bench: skipped (host load above quiet threshold cores=${CORES} threads=${THREADS})"
  exit 0
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/parallel-bench.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

for ((round = 1; round <= ROUNDS; round++)); do
  if ! load_ok >/dev/null 2>&1; then
    echo "parallel-bench: skipped (host load rose above quiet threshold before round ${round})"
    exit 0
  fi
  if (( round % 2 == 1 )); then
    order=(1 2 "$THREADS")
  else
    order=("$THREADS" 2 1)
  fi
  for threads in "${order[@]}"; do
    if [ "$threads" -eq 1 ]; then
      CORES_ARG="$SINGLE_CORE"
    else
      CORES_ARG="$PIN_CORES"
    fi
    if [ "$USE_TASKSET" = 1 ]; then
      DATAPAR_THREADS="$threads" taskset -c "$CORES_ARG" "$BIN" \
        >"$TMP/r${round}-t${threads}.out"
    else
      DATAPAR_THREADS="$threads" "$BIN" >"$TMP/r${round}-t${threads}.out"
    fi
  done
done

python3 - "$TMP" "$ROUNDS" "$THREADS" "$PIN_CORES" "$USE_TASKSET" "$REPORT" <<'PY'
import glob
import json
import os
import statistics
import sys

tmp, rounds, threads, pin_cores, use_taskset, report = sys.argv[1:7]
rounds = int(rounds)
threads = int(threads)
runs = {}
loads = []
for path in sorted(glob.glob(os.path.join(tmp, "r*-t*.out"))):
    name = os.path.basename(path)[:-4]
    round_no, thread_no = name[1:].split("-t")
    round_no, thread_no = int(round_no), int(thread_no)
    data = {}
    for line in open(path, encoding="utf-8"):
        parts = line.split()
        if not parts:
            continue
        if parts[0] == "host":
            for token in parts[1:]:
                if token.startswith("load1="):
                    loads.append(float(token.split("=", 1)[1]))
            continue
        if parts[0] == "host_end":
            for token in parts[1:]:
                if token.startswith("load1="):
                    loads.append(float(token.split("=", 1)[1]))
            continue
        if not parts[0].startswith("case="):
            continue
        case = parts[0].split("=", 1)[1]
        fields = dict(token.split("=", 1) for token in parts[1:] if "=" in token)
        hashes = tuple(sorted((k, v) for k, v in fields.items() if "hash" in k))
        data[case] = {
            "ms": float(fields["ms"]),
            "hashes": hashes,
            "detail": {k: v for k, v in fields.items() if k != "ms" and "hash" not in k},
        }
    runs[(round_no, thread_no)] = data

cases = sorted({case for data in runs.values() for case in data})
failures = []
rows = []
for case in cases:
    reference = None
    samples = {1: [], 2: [], threads: []}
    for round_no in range(1, rounds + 1):
        values = {}
        for t in (1, 2, threads):
            entry = runs.get((round_no, t), {}).get(case)
            if entry is None:
                failures.append(f"{case}: missing run round={round_no} threads={t}")
                continue
            values[t] = entry["ms"]
            samples[t].append(entry["ms"])
            hashes = entry["hashes"]
            if reference is None:
                reference = hashes
            elif hashes != reference:
                failures.append(
                    f"{case}: hash mismatch round={round_no} threads={t}: {hashes} != {reference}"
                )
        if 1 in values and threads in values and values[threads] > 0:
            pass
    if not samples[1] or not samples[threads]:
        continue
    med = {t: statistics.median(v) for t, v in samples.items() if v}
    ratios = []
    for round_no in range(1, rounds + 1):
        a = runs.get((round_no, 1), {}).get(case, {}).get("ms")
        b = runs.get((round_no, threads), {}).get(case, {}).get("ms")
        if a and b and b > 0:
            ratios.append(a / b)
    speedup = statistics.median(ratios) if ratios else float("nan")
    rows.append((case, med.get(1), med.get(2), med.get(threads), speedup))

print(
    f"parallel-bench: pinned={pin_cores if use_taskset == '1' else 'unpinned'} "
    f"threads=1/2/{threads} rounds={rounds} load1=[{min(loads):.2f},{max(loads):.2f}]"
)
for case, t1, t2, tn, speedup in rows:
    print(
        f"  {case:<14} 1t {t1:9.3f} ms  2t {t2:9.3f} ms  "
        f"{threads}t {tn:9.3f} ms  speedup {speedup:6.3f}x"
    )
if failures:
    for failure in failures:
        print(f"parallel-bench: FAIL: {failure}", file=sys.stderr)
    sys.exit(1)
if report:
    payload = {
        "pinned_cores": pin_cores if use_taskset == "1" else None,
        "rounds": rounds,
        "threads": threads,
        "load1_min": min(loads),
        "load1_max": max(loads),
        "cases": {
            case: {
                "ms_1": t1,
                "ms_2": t2,
                f"ms_{threads}": tn,
                "speedup": speedup,
            }
            for case, t1, t2, tn, speedup in rows
        },
    }
    with open(report, "w", encoding="utf-8") as fh:
        json.dump(payload, fh, indent=2)
        fh.write("\n")
print(f"parallel-bench: ok ({len(rows)} cases)")
PY
