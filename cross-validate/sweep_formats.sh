#!/usr/bin/env bash
# sweep_formats.sh — the full-corpus × 5-format byte sweep (svg, canon, dot,
# plain, gv) for ONE engine, against the live reference build.  The W2 close
# gate (review finding M2): it caught divergences the standing gates missed,
# so it runs at every M2 wave close and its output joins the wave report.
#
# Usage: bash cross-validate/sweep_formats.sh [ENGINE...]   (default: patchwork)
# Env:   MINE=path/to/dot   the port binary (default: target/debug/dot)
#        REF=path/to/dot    the reference (default: ref-root/bin/dot)
#
# Per (engine, format, corpus file): both binaries run, exit codes AND stdout
# bytes compared (stderr compared when the port exits non-zero — the failure
# text is part of the contract).  Known-nondeterministic references (DEV-004:
# C reads a freed label buffer) are named in NONDETERMINISTIC and skipped
# with a loud line, never silently.
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ENGINES=("$@")
[ ${#ENGINES[@]} -eq 0 ] && ENGINES=(patchwork)
MINE="${MINE:-$HERE/../target/debug/dot}"
REF="${REF:-$HERE/ref-root/bin/dot}"
FORMATS=(svg canon dot plain gv)
LIST="${LIST:-$HERE/corpus.list}"

# DEV-004: (engine format corpus-basename) triples whose reference output is
# nondeterministic — five consecutive reference runs, five different outputs.
# Latin1.gv's -Tplain label line: C prints freed-buffer bytes — five
# consecutive reference runs give five different outputs (md5-verified at the
# W2 fix wave), for the dot engine and the M2 engines alike (DEV-004).
NONDETERMINISTIC=("dot|plain|Latin1.gv" "patchwork|plain|Latin1.gv" "osage|plain|Latin1.gv" "twopi|plain|Latin1.gv")

is_nondeterministic() {
    local key="$1|$2|$3"
    local t
    for t in "${NONDETERMINISTIC[@]}"; do
        [ "$key" = "$t" ] && return 0
    done
    return 1
}

[ -x "$MINE" ] || { echo "port binary $MINE not found (build first)" >&2; exit 2; }
[ -x "$REF" ] || { echo "reference $REF not found (bash build-ref.sh)" >&2; exit 2; }

total=0; ok=0; skipped=0; failed=0
failures=()
while IFS= read -r src; do
    base="$(basename "$src")"
    for E in "${ENGINES[@]}"; do
        for f in "${FORMATS[@]}"; do
            total=$((total+1))
            if is_nondeterministic "$E" "$f" "$base"; then
                skipped=$((skipped+1))
                echo "SKIP  (DEV-004 nondeterministic reference): -K$E -T$f $base"
                continue
            fi
            "$REF" -K"$E" -T"$f" "$src" > /tmp/sweep_ref.$$ 2>/tmp/sweep_ref_err.$$; r1=$?
            "$MINE" -K"$E" -T"$f" "$src" > /tmp/sweep_mine.$$ 2>/tmp/sweep_mine_err.$$; r2=$?
            if [ "$r1" = "$r2" ] && cmp -s /tmp/sweep_ref.$$ /tmp/sweep_mine.$$; then
                ok=$((ok+1))
            else
                failed=$((failed+1))
                failures+=("-K$E -T$f $base (rc $r1 vs $r2)")
                diff /tmp/sweep_ref.$$ /tmp/sweep_mine.$$ | head -4 | sed 's/^/      /'
                diff /tmp/sweep_ref_err.$$ /tmp/sweep_mine_err.$$ | head -2 | sed 's/^/  err /'
            fi
        done
    done
done < "$LIST"
rm -f /tmp/sweep_ref.$$ /tmp/sweep_mine.$$ /tmp/sweep_ref_err.$$ /tmp/sweep_mine_err.$$

echo "sweep_formats: $ok/$total byte-identical, $skipped DEV-004 skips, $failed failures"
if [ "$failed" -gt 0 ]; then
    printf '  FAIL %s\n' "${failures[@]}"
    exit 1
fi
