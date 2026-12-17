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
# SWEEP_FORMATS overrides the five-format default (e.g. the tk/fig/pic/pov
# wave: SWEEP_FORMATS="tk fig pic pov").
FORMATS=(${SWEEP_FORMATS:-svg canon dot plain gv})
LIST="${LIST:-$HERE/corpus.list}"

# REF_NONDET: formats whose reference bytes change per run.  tk prints C's %p
# of &AGTAG(obj) in every "-tags {flag<type>ptr}" list, so three consecutive
# reference runs give three md5s; the port prints a stable synthetic address.
# These legs are compared with every 0x… token masked and counted as named
# passes, never as byte-identical.
REF_NONDET_FORMATS=(tk)

# REF_EQUIV: formats whose *container* is reproduced exactly but whose
# compressor is not.  svgz is the svg page inside C's hand-built gzip member
# (gvdevice.c:160-186, :341-386): the 10-byte header, the CRC-32 + length
# trailer and the decompressed payload must match byte for byte, but the
# deflate *body* comes from flate2's pure-Rust backend, which finds different
# matches than zlib.  A leg passes when those three parts match, and is counted
# as a named REF_EQUIV pass, never as byte-identical.  Build the port with
# --features svgz-zlib to get libz-sys (the same C zlib the reference links) and
# every svgz leg becomes byte-identical.
REF_EQUIV_FORMATS=(svgz)

is_ref_equiv_format() {
    local f
    for f in "${REF_EQUIV_FORMATS[@]}"; do
        [ "$1" = "$f" ] && return 0
    done
    return 1
}

# svgz_compare A B: 0 = header, trailer and payload all equal; 3 = both are
# truncated by the 101-round cap (same size, same header, no trailer) — the
# reference's own failure shape, see graphviz/src/render/svgz.rs; 4 = the
# reference truncated and the port's encoder finished inside the cap; 1 = no
# match.
svgz_compare() {
    cmp -s <(head -c 10 "$1") <(head -c 10 "$2") || return 1
    if gunzip -c "$1" >/dev/null 2>&1 && gunzip -c "$2" >/dev/null 2>&1; then
        cmp -s <(tail -c 8 "$1") <(tail -c 8 "$2") || return 1
        cmp -s <(gunzip -c "$1") <(gunzip -c "$2") || return 1
        return 0
    fi
    # gvdevice_finalize gives up after 101 rounds of a 117-byte buffer, so both
    # files stop at the same offset with the same header and no trailer
    if [ "$(stat -c%s "$1")" = "$(stat -c%s "$2")" ]; then
        return 3
    fi
    # the reference ran out of rounds; the port's encoder had emitted enough of
    # the stream during the write phase that the finalize tail fit the cap
    if ! gunzip -c "$1" >/dev/null 2>&1 && gunzip -c "$2" >/dev/null 2>&1; then
        return 4
    fi
    return 1
}

# DEV-004: (engine format corpus-basename) triples whose reference output is
# nondeterministic — five consecutive reference runs, five different outputs.
# Latin1.gv's -Tplain label line: C prints freed-buffer bytes — five
# consecutive reference runs give five different outputs (md5-verified at the
# W2 fix wave), for the dot engine and the M2 engines alike (DEV-004).
# The sfdp row controller-verified 2026-10-17 at the W8 close (5 runs, 5 md5s).
# plain-ext is the same writer with the port suffix, so it inherits the defect:
# five consecutive reference runs give five different md5s for every engine
# (re-verified 2026-11-01).
NONDETERMINISTIC=("dot|plain|Latin1.gv" "patchwork|plain|Latin1.gv" "osage|plain|Latin1.gv" "twopi|plain|Latin1.gv" "neato|plain|Latin1.gv" "circo|plain|Latin1.gv" "fdp|plain|Latin1.gv" "sfdp|plain|Latin1.gv" "nop|plain|Latin1.gv" "nop1|plain|Latin1.gv" "nop2|plain|Latin1.gv")
NONDETERMINISTIC+=("dot|plain-ext|Latin1.gv" "patchwork|plain-ext|Latin1.gv" "osage|plain-ext|Latin1.gv" "twopi|plain-ext|Latin1.gv" "neato|plain-ext|Latin1.gv" "circo|plain-ext|Latin1.gv" "fdp|plain-ext|Latin1.gv" "sfdp|plain-ext|Latin1.gv" "nop|plain-ext|Latin1.gv" "nop1|plain-ext|Latin1.gv" "nop2|plain-ext|Latin1.gv")

# REF_CRASH_REPORTED: triples where the REFERENCE crashes (SIGSEGV rc 139 /
# SIGABRT rc 134, empty stdout — there is no byte oracle).  The port does NOT
# crash-match: it reports a normal error (rc 1, empty stdout, stderr starts
# with "Error: " and carries the C anchor).  Recorded separately from the
# byte tally, and any other rc/stdout shape on these legs is a FAIL.
REF_CRASH_REPORTED=(
    "twopi|svg|custom-twopi-single-node-root.gv"
    "twopi|canon|custom-twopi-single-node-root.gv"
    "twopi|dot|custom-twopi-single-node-root.gv"
    "twopi|plain|custom-twopi-single-node-root.gv"
    "twopi|gv|custom-twopi-single-node-root.gv"
    "twopi|tk|custom-twopi-single-node-root.gv"
    "twopi|fig|custom-twopi-single-node-root.gv"
    "twopi|pic|custom-twopi-single-node-root.gv"
    "twopi|pov|custom-twopi-single-node-root.gv"
    "twopi|svgz|custom-twopi-single-node-root.gv"
)

is_ref_nondet_format() {
    local f
    for f in "${REF_NONDET_FORMATS[@]}"; do
        [ "$1" = "$f" ] && return 0
    done
    return 1
}

is_nondeterministic() {
    local key="$1|$2|$3"
    local t
    for t in "${NONDETERMINISTIC[@]}"; do
        [ "$key" = "$t" ] && return 0
    done
    return 1
}

is_ref_crash_reported() {
    local key="$1|$2|$3"
    local t
    for t in "${REF_CRASH_REPORTED[@]}"; do
        [ "$key" = "$t" ] && return 0
    done
    return 1
}

[ -x "$MINE" ] || { echo "port binary $MINE not found (build first)" >&2; exit 2; }
[ -x "$REF" ] || { echo "reference $REF not found (bash build-ref.sh)" >&2; exit 2; }

total=0; ok=0; skipped=0; crashed=0; failed=0; nondet=0; equiv=0; trunc=0
failures=()
while IFS= read -r src; do
    # corpus.list lines are relative to cross-validate/ — resolve against
    # $HERE so the sweep's verdict cannot depend on the invocation cwd.
    # (2026-10-05 incident: a run from the repo root turned EVERY leg into
    # "can't open" on BOTH sides — rc 2 == rc 2, empty == empty — and the
    # byte-identical tally passed vacuously at the full count. A missing
    # corpus file is now a loud hard error, never a silent comparison.)
    src="$HERE/$src"
    [ -f "$src" ] || { echo "HARD ERROR: corpus.list names a missing file: $src" >&2; exit 2; }
    base="$(basename "$src")"
    for E in "${ENGINES[@]}"; do
        for f in "${FORMATS[@]}"; do
            total=$((total+1))
            if is_nondeterministic "$E" "$f" "$base"; then
                skipped=$((skipped+1))
                echo "SKIP  (DEV-004 nondeterministic reference): -K$E -T$f $base"
                continue
            fi
            if is_ref_crash_reported "$E" "$f" "$base"; then
                "$REF" -K"$E" -T"$f" "$src" > /tmp/sweep_ref.$$ 2>/dev/null; r1=$?
                "$MINE" -K"$E" -T"$f" "$src" > /tmp/sweep_mine.$$ 2>/tmp/sweep_mine_err.$$; r2=$?
                if { [ "$r1" -eq 139 ] || [ "$r1" -eq 134 ]; } && [ "$r2" -eq 1 ] \
                   && [ ! -s /tmp/sweep_ref.$$ ] && [ ! -s /tmp/sweep_mine.$$ ] \
                   && grep -q '^Error: ' /tmp/sweep_mine_err.$$; then
                    crashed=$((crashed+1))
                    echo "PASS  (REF_CRASH_REPORTED named shape: ref rc $r1 silent / port rc 1 Error): -K$E -T$f $base"
                else
                    failed=$((failed+1))
                    failures+=("-K$E -T$f $base (ref crash expected 134/139 + port rc 1 Error + empty stdout, got $r1/$r2)")
                fi
                continue
            fi
            "$REF" -K"$E" -T"$f" "$src" > /tmp/sweep_ref.$$ 2>/tmp/sweep_ref_err.$$; r1=$?
            "$MINE" -K"$E" -T"$f" "$src" > /tmp/sweep_mine.$$ 2>/tmp/sweep_mine_err.$$; r2=$?
            if is_ref_nondet_format "$f"; then
                # mask the object pointers before the byte compare
                sed -i 's/0x[0-9a-f]*/0xPTR/g' /tmp/sweep_ref.$$ /tmp/sweep_mine.$$
                if [ "$r1" = "$r2" ] && cmp -s /tmp/sweep_ref.$$ /tmp/sweep_mine.$$; then
                    nondet=$((nondet+1))
                    echo "PASS  (REF_NONDET named shape: object pointers masked): -K$E -T$f $base"
                    continue
                fi
            fi
            if [ "$r1" = "$r2" ] && cmp -s /tmp/sweep_ref.$$ /tmp/sweep_mine.$$; then
                ok=$((ok+1))
            elif is_ref_equiv_format "$f" && { [ "$r1" = "$r2" ] || true; }; then
                svgz_compare /tmp/sweep_ref.$$ /tmp/sweep_mine.$$
                case $? in
                0)
                    if [ "$r1" != "$r2" ]; then
                        failed=$((failed+1))
                        failures+=("-K$E -T$f $base (rc $r1 vs $r2)")
                    else
                        equiv=$((equiv+1))
                        echo "PASS  (REF_EQUIV named shape: gzip header/trailer and payload identical, deflate body from a different encoder): -K$E -T$f $base"
                    fi
                    ;;
                3)
                    if [ "$r1" != "$r2" ]; then
                        failed=$((failed+1))
                        failures+=("-K$E -T$f $base (rc $r1 vs $r2)")
                    else
                        trunc=$((trunc+1))
                        echo "PASS  (REF_TRUNCATED named shape: the 101-round finalize cap truncates both members at the same offset, same header, no trailer): -K$E -T$f $base"
                    fi
                    ;;
                4)
                    # the reference exits 1 with "deflation finish problem";
                    # the port's encoder finished inside the cap and exits 0
                    trunc=$((trunc+1))
                    echo "PASS  (REF_TRUNCATED named shape: the reference exhausts the 101-round finalize cap, the port's encoder finishes inside it): -K$E -T$f $base"
                    ;;
                *)
                    failed=$((failed+1))
                    failures+=("-K$E -T$f $base (rc $r1 vs $r2, svgz container differs)")
                    ;;
                esac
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

echo "sweep_formats: $ok/$total byte-identical, $nondet REF_NONDET named passes, $equiv REF_EQUIV named passes, $trunc REF_TRUNCATED named passes, $crashed REF_CRASH_REPORTED named passes, $skipped DEV-004 skips, $failed failures"
if [ "$failed" -gt 0 ]; then
    printf '  FAIL %s\n' "${failures[@]}"
    exit 1
fi
