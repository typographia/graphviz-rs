#!/usr/bin/env bash
# officials-supervisor.sh — drive the wave-close officials runs for a LIST of
# engines, STRICTLY ONE AT A TIME, surviving session teardown AND reboots
# (rebuilt 2026-10-16 after the 10-08 reboot wiped the previous instance).
#
# Why: an engine's officials run is a multi-hour-to-multi-day job (circo's
# crossings-l reference leg alone ran ~66 min at first measure); a teardown
# must not cost the run, and two harness instances must never run
# concurrently — they interleave their BASELINE.tsv/md appends AND contend
# for the pinned cores.
#
# Env: ENGINES (default "circo fdp"), ATTEMPTS (per engine, default 8)
set -u
ENGINES="${ENGINES:-circo fdp}"
ATTEMPTS="${ATTEMPTS:-8}"
REPO=/home/nzinfo/src.svg/graphviz-rs
cd "$REPO" || exit 1

for E in $ENGINES; do
    LOG="/tmp/officials-$E.log"
    attempt=0
    while [ "$attempt" -lt "$ATTEMPTS" ]; do
        # a harness of ANY engine running — wait for it rather than racing it
        if pgrep -f "cross-validate/perf_harness.sh" > /dev/null 2>&1; then
            sleep 120
            continue
        fi
        # terminal for this engine: a completed section was appended (BASELINE
        # write) or the run hit the M2 ceiling (which exits before appending)
        if grep -qE "wrote .*BASELINE|exceeds the 2\.0 ceiling" "$LOG" 2>/dev/null; then
            echo "=== supervisor: $E terminal in $LOG, next engine $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$LOG"
            break
        fi
        attempt=$((attempt + 1))
        echo "=== supervisor: ENGINE=$E attempt $attempt at $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$LOG"
        ENGINE="$E" bash cross-validate/perf_harness.sh >> "$LOG" 2>&1
        echo "=== supervisor: ENGINE=$E attempt $attempt exited rc=$? at $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$LOG"
        sleep 60
    done
done
echo "=== supervisor: all engines done at $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> /tmp/officials-supervisor.log
