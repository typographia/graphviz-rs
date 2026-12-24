#!/usr/bin/env bash
# T-143 parallel correctness gate: a fixed deterministic workload must print
# byte-identical output at 1 / 2 / 4 threads (`DATAPAR_THREADS`).
#
# Skips cleanly when the `datapar` feature is absent or the host reports a
# single core.  Never affects default builds: it only runs the opt-in example.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

if ! grep -qE '^[[:space:]]*datapar[[:space:]]*=' graphviz/Cargo.toml; then
    echo "parallel-parity: skipped (datapar feature not defined)"
    exit 0
fi

CORES="$( (nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1) | head -n1)"
if [[ ! "$CORES" =~ ^[0-9]+$ ]]; then
    CORES=1
fi
if (( CORES < 2 )); then
    echo "parallel-parity: skipped (single-core host, ${CORES} cpu)"
    exit 0
fi

run_once() {
    local threads="$1"
    DATAPAR_THREADS="$threads" cargo run -q -p graphviz-rs \
        --example datapar_parity --features datapar,layout-tala
}

REFERENCE="$(run_once 1)"
if [[ -z "$REFERENCE" ]]; then
    echo "parallel-parity: FAIL (empty output at 1 thread)" >&2
    exit 1
fi

for threads in 2 4; do
    actual="$(run_once "$threads")"
    if [[ "$actual" != "$REFERENCE" ]]; then
        echo "parallel-parity: FAIL (threads=$threads)" >&2
        echo "  1 thread : $REFERENCE" >&2
        echo "  $threads threads: $actual" >&2
        exit 1
    fi
done

echo "parallel-parity: ok ($REFERENCE, threads 1/2/4)"
