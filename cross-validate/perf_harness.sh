#!/usr/bin/env bash
# T9 timing harness — ours vs the C reference over corpus-perf.
#
# Protocol (perf-brief 2026-09-30, Phase A):
#   * release-quality builds of ours: `cargo build --profile perf` (the GATE
#     binary; the root [profile.release] is the wasm size profile,
#     opt-level="z" — measuring the gate against it would strawman ourselves)
#     plus `cargo build --release` for a second column that quantifies the
#     size-profile lever for Phase C.
#   * both binaries pinned to the SAME fixed core set via `taskset -c`
#     (default 2,3 — override with TASKSET_CORES="a,b"); recorded in output.
#   * per file: 1 warmup per binary, then 5 timed rounds INTERLEAVED
#     ours-perf / ours-rel / ref — interleaving cancels thermal/frequency
#     drift (governor is powersave: single-file spread ~40% run-to-run was
#     observed; min-of-5 is the mitigation).  MIN is the statistic, MEDIAN
#     reported alongside.
#   * invocation shape (identical for all three binaries):
#         dot -Tsvg -o /dev/null <file.gv>
#   * precondition: perf-corpus byte-exactness must be green first
#     (generate_corpus_perf.sh --check) — timing a drifted binary is noise.
#
# Output: per-file ours_perf_ms / ours_rel_ms / ref_ms / ratios + TOTAL row
# appended to corpus-perf/BASELINE.tsv (append-only: a dated section per run,
# history is part of the deliverable) and a human section in BASELINE.md.
# The ≤2× wave gate = SUM of per-file MINs, ours-perf column vs ref.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PERF="$HERE/corpus-perf"
TSV="$PERF/BASELINE.tsv"
MD="$PERF/BASELINE.md"
CORES="${TASKSET_CORES:-2,3}"
ROUNDS="${ROUNDS:-5}"
# Protocol amendment 2026-10-17 (user directive: a dev-speed signal for the
# engines whose reference runtime is inherently multi-hour — circo): HEAVY_FILES
# lists basenames measured at HEAVY_ROUNDS (default 1) instead of ROUNDS.  The
# corpus is NEVER skipped — every file is still measured; only the round count
# differs, and the BASELINE row records the split verbatim.  Default (no env)
# remains the untouched close protocol: ROUNDS everywhere.
HEAVY_FILES="${HEAVY_FILES:-}"
HEAVY_ROUNDS="${HEAVY_ROUNDS:-1}"
# SKIP_FILES — DEV-TIER ONLY: basenames excluded from THIS run's timing so a
# fast signal does not wait on multi-hour reference legs.  Never set by the
# close protocol; the skip set is printed loudly and recorded in the BASELINE
# row, and the close-bar run for the same engine MUST cover those files.
SKIP_FILES="${SKIP_FILES:-}"
# NO_ORACLE — (engine basename) pairs where the REFERENCE cannot produce a
# timing oracle: it aborts deterministically on its own defect while the
# port completes (the W8 close's circo-xlabel-fix adjudication: wideflat-m
# dies of glibc heap corruption — "double free or corruption (!prev)" from
# remove_pair_edges' clone churn, 3/3 runs — while the port completes rc 0
# with full output).  Named-passed loudly and excluded from the run (an
# abort time is not a layout time); never counted toward the TOTAL.
NO_ORACLE="${NO_ORACLE:-circo|perf-wideflat-m.gv}"
# The M2 per-engine measurement mode (design 2026-10-03-m2-all-engines-design.md
# §6.2 item 5, §10 signature ruling 3): ENGINE=<spelling> times that engine's
# `dot -K<E> -Tsvg` over the same 10 perf corpus files, appends its own dated
# BASELINE section, and carries the SAME TOTAL <= 2.0 ceiling check as the dot
# gate (measurement-only otherwise — no per-file bar exists for M2).  The
# controller runs officials; implementers build the table mode.
ENGINE="${ENGINE:-dot}"

command -v taskset > /dev/null || { echo "ERROR: taskset not found" >&2; exit 1; }
command -v cargo   > /dev/null || { echo "ERROR: cargo not found" >&2; exit 1; }
[ -d "$PERF" ] && compgen -G "$PERF/*.gv" > /dev/null || {
  echo "ERROR: no corpus-perf sources (run cross-validate/generate_corpus_perf.sh)" >&2; exit 1; }

echo "=== perf harness: building ours (profile perf + release) — cached when fresh"
cargo build --profile perf -p graphviz-rs --quiet 2>&1 | grep -v Compiling || true
cargo build --release      -p graphviz-rs --quiet 2>&1 | grep -v Compiling || true
OURS_PERF="$HERE/../target/perf/dot"
OURS_REL="$HERE/../target/release/dot"
REF="$HERE/ref-root/bin/dot"
for b in "$OURS_PERF" "$OURS_REL" "$REF"; do
  [ -x "$b" ] || { echo "ERROR: binary missing: $b" >&2; exit 1; }
done

if [ "$ENGINE" = "dot" ]; then
  echo "=== perf harness: correctness precondition (--check)"
  bash "$HERE/generate_corpus_perf.sh" --check
else
  # the corpus-perf goldens are the DOT engine's bytes; an engine run has no
  # byte precondition yet (its wave's sweep is the correctness gate) — record
  # rc agreement between ours and the reference per file instead.  DEV-TIER
  # SKIP_FILES files skip the precondition here too (the close-bar run
  # covers them); the skip set is echoed below when the FILES filter builds.
  echo "=== perf harness: ENGINE=$ENGINE rc-agreement precondition"
  for f in "$PERF"/*.gv; do
    base="$(basename "$f" .gv)"
    skip=""
    for s in $SKIP_FILES; do [ "$s" = "$base" ] && skip=1; done
    for pair in $NO_ORACLE; do [ "$pair" = "$ENGINE|$base.gv" ] && skip=1; done
    [ -n "$skip" ] && continue
    ours_rc=0; "$HERE/../target/perf/dot" -K"$ENGINE" -Tsvg -o /dev/null "$f" >/dev/null 2>&1 || ours_rc=$?
    ref_rc=0;  taskset -c "$CORES" "$REF" -K"$ENGINE" -Tsvg -o /dev/null "$f" >/dev/null 2>&1 || ref_rc=$?
    if [ "$ours_rc" = "$ref_rc" ]; then continue; fi
    # CRASH_FOR_CRASH parity (the sweep's named shape, A6/ruling-2 class):
    # the reference dies silently (SIGABRT/SIGSEGV) at a C-side defect while
    # the port takes the documented LOUD abort (rc 101) — both with empty
    # stdout.  Anything else is a hard error.
    if [ "$ref_rc" -eq 134 ] || [ "$ref_rc" -eq 139 ]; then
      ref_out="$PERF/.pc_ref.$$"; ours_out="$PERF/.pc_ours.$$"
      taskset -c "$CORES" "$REF" -K"$ENGINE" -Tsvg -o "$ref_out" "$f" >/dev/null 2>&1 || true
      "$HERE/../target/perf/dot" -K"$ENGINE" -Tsvg -o "$ours_out" "$f" >/dev/null 2>&1 || true
      ro=$( [ -s "$ref_out" ] && echo nonempty || echo empty)
      oo=$( [ -s "$ours_out" ] && echo nonempty || echo empty)
      rm -f "$ref_out" "$ours_out"
      if [ "$ro" = "empty" ] && [ "$oo" = "empty" ] && [ "$ours_rc" -eq 101 ]; then
        echo "PASS  (CRASH_FOR_CRASH named shape: ref rc $ref_rc silent / port rc 101 loud): $(basename "$f")"
        continue
      fi
    fi
    echo "ERROR: rc mismatch on $f (ours $ours_rc vs ref $ref_rc)" >&2; exit 1
  done
fi

FILES=()
for f in "$PERF"/*.gv; do FILES+=("$f"); done
if [ -n "$NO_ORACLE" ]; then
  FILTERED=()
  for f in "${FILES[@]}"; do
    base="$(basename "$f" .gv)"
    skip=""
    for pair in $NO_ORACLE; do
      [ "$pair" = "$ENGINE|$base.gv" ] && { skip=1; echo "SKIP  (NO_ORACLE named reference defect): -K$ENGINE $base" >&2; }
    done
    [ -z "$skip" ] && FILTERED+=("$f")
  done
  FILES=("${FILTERED[@]}")
fi
if [ -n "$SKIP_FILES" ]; then
  echo "=== perf harness: DEV-TIER SKIP (close bar MUST cover these): $SKIP_FILES" >&2
  FILTERED=()
  for f in "${FILES[@]}"; do
    base="$(basename "$f" .gv)"
    skip=""
    for s in $SKIP_FILES; do [ "$s" = "$base" ] && skip=1; done
    [ -z "$skip" ] && FILTERED+=("$f")
  done
  FILES=("${FILTERED[@]}")
fi

# one timed run -> milliseconds (float, 3 decimals); stdout discarded
time_ms() { # $1=binary $2=file
  local t0 t1
  t0=$(date +%s.%N)
  taskset -c "$CORES" "$1" -K"$ENGINE" -Tsvg -o /dev/null "$2" > /dev/null 2>&1
  t1=$(date +%s.%N)
  awk -v a="$t0" -v b="$t1" 'BEGIN{printf "%.3f", (b-a)*1000}'
}

min_of() { # args: numbers
  local m="$1"; shift
  local x
  for x in "$@"; do [ "$(awk -v a="$x" -v b="$m" 'BEGIN{print (a<b)?1:0}')" = "1" ] && m="$x"; done
  printf '%s' "$m"
}

median_of() { # args: numbers (odd count)
  printf '%s\n' "$@" | sort -g | awk '{a[NR]=$1} END{print a[int((NR+1)/2)]}'
}

STAMP="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
CPU_MODEL="$(lscpu | awk -F': *' '/Model name/{print $2; exit}')"
CPU_N="$(nproc)"
GOV="$(cat /sys/devices/system/cpu/cpu${CORES%%,*}/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
KERNEL="$(uname -r)"

echo "=== perf harness: timing (engine=$ENGINE cores=$CORES rounds=$ROUNDS, min of interleaved)"
[ -n "$HEAVY_FILES" ] && echo "=== perf harness: heavy-file rounds split (amendment 2026-10-17): $HEAVY_FILES at ROUNDS=$HEAVY_ROUNDS"
HDR="file	ours_perf_ms	ours_rel_ms	ref_ms	ratio_perf	ratio_rel"
SUM_PERF=0; SUM_REL=0; SUM_REF=0
ROWS=()
for f in "${FILES[@]}"; do
  base="$(basename "$f" .gv)"
  rounds="$ROUNDS"
  for h in $HEAVY_FILES; do
    [ "$h" = "$base" ] && rounds="$HEAVY_ROUNDS"
  done
  # warmup — one per binary, not timed
  taskset -c "$CORES" "$OURS_PERF" -Tsvg -o /dev/null "$f" > /dev/null 2>&1
  taskset -c "$CORES" "$OURS_REL"  -Tsvg -o /dev/null "$f" > /dev/null 2>&1
  taskset -c "$CORES" "$REF"       -Tsvg -o /dev/null "$f" > /dev/null 2>&1
  P=(); R=(); F=()
  for ((i = 1; i <= rounds; i++)); do
    P+=("$(time_ms "$OURS_PERF" "$f")")
    R+=("$(time_ms "$OURS_REL" "$f")")
    F+=("$(time_ms "$REF" "$f")")
  done
  pmin="$(min_of "${P[@]}")"; pmed="$(median_of "${P[@]}")"
  rmin="$(min_of "${R[@]}")"; rmed="$(median_of "${R[@]}")"
  fmin="$(min_of "${F[@]}")"; fmed="$(median_of "${F[@]}")"
  ratio="$(awk -v a="$pmin" -v b="$fmin" 'BEGIN{printf "%.2f", a/b}')"
  ratior="$(awk -v a="$rmin" -v b="$fmin" 'BEGIN{printf "%.2f", a/b}')"
  SUM_PERF="$(awk -v s="$SUM_PERF" -v x="$pmin" 'BEGIN{printf "%.3f", s+x}')"
  SUM_REL="$(awk -v s="$SUM_REL" -v x="$rmin" 'BEGIN{printf "%.3f", s+x}')"
  SUM_REF="$(awk -v s="$SUM_REF" -v x="$fmin" 'BEGIN{printf "%.3f", s+x}')"
  ROWS+=("$(printf '%s\t%s\t%s\t%s\t%s\t%s' "$base" "$pmin" "$rmin" "$fmin" "$ratio" "$ratior")")
  printf '  %-22s ours_perf %8s ms (med %8s)  ours_rel %8s ms  ref %8s ms (med %8s)  ratio_perf %5s\n' \
    "$base" "$pmin" "$pmed" "$rmin" "$fmin" "$fmed" "$ratio"
done
TOT_RATIO="$(awk -v a="$SUM_PERF" -v b="$SUM_REF" 'BEGIN{printf "%.2f", a/b}')"
TOT_RATIO_R="$(awk -v a="$SUM_REL" -v b="$SUM_REF" 'BEGIN{printf "%.2f", a/b}')"
TOT_ROW="$(printf 'TOTAL\t%s\t%s\t%s\t%s\t%s' "$SUM_PERF" "$SUM_REL" "$SUM_REF" "$TOT_RATIO" "$TOT_RATIO_R")"
printf '  %-22s ours_perf %8s ms             ours_rel %8s ms  ref %8s ms          ratio_perf %5s  <- CEILING (<=2.00, M2 signature ruling 3)\n' \
  "TOTAL" "$SUM_PERF" "$SUM_REL" "$SUM_REF" "$TOT_RATIO"
AWK_OK="$(awk -v r="$TOT_RATIO" 'BEGIN{print (r<=2.0)?1:0}')"
if [ "$AWK_OK" != "1" ]; then
  echo "ERROR: ENGINE=$ENGINE TOTAL ratio_perf $TOT_RATIO exceeds the 2.0 ceiling (signature ruling 3)" >&2
  exit 1
fi

# ---------------------------------------------------- BASELINE.tsv (append-only)
if [ ! -f "$TSV" ]; then
  printf '# corpus-perf baseline — cross-validate/perf_harness.sh (append-only; one dated section per run)\n' > "$TSV"
fi
{
  printf '\n# ==== RUN %s  engine=%s  taskset -c %s  rounds=%s (MIN of interleaved) ====\n' "$STAMP" "$ENGINE" "$CORES" "$ROUNDS"
  printf '%s\n' "$HDR"
  for r in "${ROWS[@]}"; do printf '%s\n' "$r"; done
  printf '%s\n' "$TOT_ROW"
} >> "$TSV"

# ---------------------------------------------------- BASELINE.md (append-only)
if [ ! -f "$MD" ]; then
  {
    printf '# corpus-perf BASELINE (T9) — history, newest section last\n\n'
    printf 'Gate column: **ratio_perf** (`--profile perf` build vs the C reference); '
    printf '`ratio_rel` is the wasm size profile (`--release`, opt-level="z") shown for the Phase C profile lever.\n\n'
  } > "$MD"
fi
{
  printf '\n---\n\n## Run %s (engine=%s)\n\n' "$STAMP" "$ENGINE"
  printf '| item | value |\n|---|---|\n'
  printf '| CPU | %s |\n' "$CPU_MODEL"
  printf '| cores | %s |\n' "$CPU_N"
  printf '| governor | %s (noise source — min-of-%s interleaved is the mitigation) |\n' "$GOV" "$ROUNDS"
  printf '| kernel | %s |\n' "$KERNEL"
  printf '| taskset cores | %s |\n' "$CORES"
  printf '| engine | %s |\n' "$ENGINE"
  printf '| date | %s |\n' "$STAMP"
  if [ -n "$HEAVY_FILES" ]; then
    printf '| rounds split | %s files at ROUNDS=%s (amendment 2026-10-17, user directive: dev-speed officials for multi-hour reference runtimes; the corpus is NOT skipped — every file measured, heavy files at min-of-%s) |\n' "$(echo "$HEAVY_FILES" | wc -w)" "$HEAVY_ROUNDS" "$HEAVY_ROUNDS"
  fi
  if [ -n "$SKIP_FILES" ]; then
    printf '| DEV-TIER skip | %s (NOT measured in this run; the close-bar run for this engine covers them) |\n' "$SKIP_FILES"
  fi
  # live value, not a hardcoded claim: paranoid>=2 blocks perf record/stat
  # (user-granted sudo applied paranoid=1 on 2026-09-30; the sysctl is
  # runtime-only — re-apply after reboot, Phase C step 0)
  PARANOID=$(cat /proc/sys/kernel/perf_event_paranoid 2>/dev/null || echo '?')
  printf '| timing note | single-file spread up to ~40%% under powersave was observed; the ~10%% acceptance applies to TOTALS only. kernel.perf_event_paranoid=%s (>=2 blocks `perf record/stat`; re-apply `sudo sysctl -w kernel.perf_event_paranoid=1` after reboot). |\n\n' "$PARANOID"
  printf '| file | ours_perf_ms (min) | ours_rel_ms (min) | ref_ms (min) | ratio_perf (gate) | ratio_rel |\n|---|---|---|---|---|---|\n'
  for r in "${ROWS[@]}"; do
    printf '| %s |\n' "$(printf '%s' "$r" | tr '\t' '|')"
  done
  printf '| **TOTAL** | **%s** | **%s** | **%s** | **%s** | **%s** |\n' \
    "$SUM_PERF" "$SUM_REL" "$SUM_REF" "$TOT_RATIO" "$TOT_RATIO_R"
} >> "$MD"

echo "=== perf harness: wrote $TSV and $MD (appended run $STAMP, engine=$ENGINE)"
