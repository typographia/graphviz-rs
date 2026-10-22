#!/usr/bin/env bash
# ref_nondet_probe.sh — prove that the reference's own fdp output depends on
# the allocator (spec docs/specs/2026-10-22-rebuild-stderr-report.md §6).
#
# lib/fdpgen/layout.c orders derived-graph edges by comparing node_t* values
# (:466 `hd > tl`, :501 `dn > m`, :634 `n < other`), so -Kfdp's geometry is a
# function of the input AND of the addresses the allocator returns.  This
# script shows that by changing nothing but the malloc configuration.
#
# Usage:
#   bash cross-validate/ref_nondet_probe.sh [GRAPH.gv...]
#       default: every graph in cross-validate/corpus.list
#
# Env:
#   REF=path/to/dot      the pinned reference (default: ref-root/bin/dot)
#   ENGINE=K             engine to probe (default: fdp; dot/neato/sfdp show 0)
#   FORMAT=T             format (default: svg; canon is immune — no coordinates)
#   DYN=path/to/dot      optional dynamically linked build of the same commit;
#                        when set, a third column runs it under
#                        LD_PRELOAD=$JEM (the "different malloc library" leg)
#   JEM=path/to/libjemalloc.so.2
#
# The static reference cannot be LD_PRELOADed, hence DYN.  To build one:
#   cp -a graphviz-16.1.0 /tmp/gv-src-dyn && rm /tmp/gv-src-dyn/.git
#   cd /tmp/gv-src-dyn && make distclean && ./configure --with-pangocairo=no \
#     --prefix=/tmp/gv-dyn-root ... (same switches as build-ref.sh, shared) ...
#   make -j$(nproc) && make install
# Dropping .git makes gen_version.py take its "cannot query Git => STABLE"
# branch, so the dynamic build still reports 16.1.0 and its default-glibc
# output is byte-identical to the pinned static reference (the control).
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF="${REF:-$HERE/ref-root/bin/dot}"
DYN="${DYN:-}"
JEM="${JEM:-/usr/lib/x86_64-linux-gnu/libjemalloc.so.2}"
ENGINE="${ENGINE:-fdp}"
FORMAT="${FORMAT:-svg}"

[ -x "$REF" ] || { echo "ref_nondet_probe: no reference at $REF (build it first)" >&2; exit 1; }

GRAPHS=("$@")
if [ ${#GRAPHS[@]} -eq 0 ]; then
    while IFS= read -r line; do
        case "$line" in ''|'#'*) continue;; esac
        GRAPHS+=("$HERE/$line")
    done < "$HERE/corpus.list"
fi

md5_of() { md5sum | cut -c1-12; }
run() { timeout 60 "$@" 2>/dev/null | md5_of; }

same=0; diff=0; jdiff=0; n=0
printf '%-40s %-14s %-14s %s\n' graph "default" "tcache=0" "jemalloc"
for g in "${GRAPHS[@]}"; do
    [ -f "$g" ] || { echo "missing $g" >&2; continue; }
    n=$((n+1))
    h1=$(run "$REF" -K"$ENGINE" -T"$FORMAT" "$g")
    h2=$(GLIBC_TUNABLES=glibc.malloc.tcache_count=0 run "$REF" -K"$ENGINE" -T"$FORMAT" "$g")
    h3="-"
    if [ -n "$DYN" ] && [ -x "$DYN" ]; then
        h3=$(LD_PRELOAD="$JEM" run "$DYN" -K"$ENGINE" -T"$FORMAT" "$g")
        [ "$h1" = "$h3" ] || jdiff=$((jdiff+1))
    fi
    if [ "$h1" = "$h2" ]; then
        same=$((same+1)); mark="same"
    else
        diff=$((diff+1)); mark="DIFF"
    fi
    printf '%-40s %-14s %-14s %-14s %s\n' "$(basename "$g")" "$h1" "$h2" "$h3" "$mark"
done

echo
echo "-K$ENGINE -T$FORMAT over $n graphs: $diff differ between glibc default and tcache_count=0 ($same identical)"
[ -n "$DYN" ] && echo "jemalloc vs glibc default: $jdiff / $n differ"
