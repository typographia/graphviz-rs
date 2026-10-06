#!/usr/bin/env bash
# randiff_batch.sh — the batch-B randiff gate (W5): every graph in
# c_harness/w5-probes/randiff/ through plain/svg/canon against the live
# reference, byte-compared.  600 = 200 graphs x 3 formats, 0 diff.
#
# Usage: bash cross-validate/c_harness/randiff_batch.sh [ENGINE]   (default neato)
# Env:   MINE=path/to/dot   the port binary (default: target/debug/dot, $HERE-anchored)
#        REF=path/to/dot    the reference (default: ref-root/bin/dot)
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ENGINE="${1:-neato}"
MINE="${MINE:-$HERE/../../target/debug/dot}"
REF="${REF:-$HERE/../ref-root/bin/dot}"
DIR="$HERE/w5-probes/randiff"
FORMATS=(plain svg canon)

[ -x "$MINE" ] || { echo "port binary $MINE not found (build first)" >&2; exit 2; }
[ -x "$REF" ] || { echo "reference $REF not found" >&2; exit 2; }
[ -d "$DIR" ] || { echo "corpus dir $DIR missing" >&2; exit 2; }

total=0; ok=0; failed=0
failures=()
shopt -s nullglob
for src in "$DIR"/*.gv; do
    for f in "${FORMATS[@]}"; do
        total=$((total+1))
        "$REF" -K"$ENGINE" -T"$f" "$src" > /tmp/rd_ref.$$ 2>/dev/null; r1=$?
        "$MINE" -K"$ENGINE" -T"$f" "$src" > /tmp/rd_mine.$$ 2>/dev/null; r2=$?
        if [ "$r1" = "$r2" ] && cmp -s /tmp/rd_ref.$$ /tmp/rd_mine.$$; then
            ok=$((ok+1))
        else
            failed=$((failed+1))
            failures+=("-K$ENGINE -T$f $(basename "$src") (rc $r1 vs $r2)")
        fi
    done
done
rm -f /tmp/rd_ref.$$ /tmp/rd_mine.$$

echo "randiff_batch: $ok/$total byte-identical, $failed failures"
if [ "$failed" -gt 0 ]; then
    printf '  FAIL %s\n' "${failures[@]}" | head -20
    exit 1
fi
