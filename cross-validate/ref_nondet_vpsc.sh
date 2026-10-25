#!/usr/bin/env bash
# ref_nondet_vpsc.sh — prove that the reference's own overlap=vpsc output
# depends on the allocator (the VPSC WAVE ruling in migration/RULEBOOK.md §9).
#
# lib/vpsc/generate-constraints.cpp orders the scanline with CmpNodePos, which
# falls back to comparing Node* addresses (generate-constraints.cpp:70-78).
# genXConstraints frees its Nodes at the end of the pass and genYConstraints
# reuses those chunks, so two nodes with EXACTLY equal scan positions can come
# out in either order — and the merge order decides which one ends up lower.
#
# The graph below is the minimal reproducer (found by shrinking
# s15graph14.gv): two boxes with the same y.  Nothing but the malloc
# configuration changes between the first two columns.
#
# Usage: bash cross-validate/ref_nondet_vpsc.sh [GRAPH.gv...]
#   (default: the built-in two-node reproducer, then /tmp/ov/s15*14.gv when
#    present)
#
# Env: REF=path/to/dot (default: ref-root/bin/dot)
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF="${REF:-$HERE/ref-root/bin/dot}"
PORT="${PORT:-$HERE/../target/debug/dot}"

[ -x "$REF" ] || { echo "ref_nondet_vpsc: no reference at $REF (build it first)" >&2; exit 1; }

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
cat > "$tmp" <<'GRAPH'
graph G {
 node [shape=box];
 n2 [pos="-0.203,0.361!"];
 n11 [pos="-1.215,0.361!"];
}
GRAPH

md5_of() { md5sum | cut -c1-12; }
run() { timeout 60 "$@" 2>/dev/null | md5_of; }

graphs=("$@")
[ ${#graphs[@]} -eq 0 ] && graphs=("$tmp" "$HERE/../tmp/ov/s15graph14.gv" "$HERE/../tmp/ov/s15digraph14.gv")

flips=0
printf '%-24s %-14s %-14s %s\n' graph "ref default" "ref tcache=0" "port"
for g in "${graphs[@]}"; do
    [ -f "$g" ] || continue
    h1=$(run "$REF" -Knop1 -Tplain -Goverlap=vpsc "$g")
    h2=$(GLIBC_TUNABLES=glibc.malloc.tcache_count=0 run "$REF" -Knop1 -Tplain -Goverlap=vpsc "$g")
    h3=$([ -x "$PORT" ] && run "$PORT" -Knop1 -Tplain -Goverlap=vpsc "$g" || echo '-')
    [ "$h1" != "$h2" ] && flips=$((flips+1))
    printf '%-24s %-14s %-14s %s\n' "$(basename "$g")" "$h1" "$h2" "$h3"
done
echo "flipped: $flips (the port follows the tcache=0 column)"

