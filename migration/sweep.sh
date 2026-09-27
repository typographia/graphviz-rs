#!/usr/bin/env bash
# Deterministic gap-site enumeration for the M1 port surface (kit prompt 02,
# "by grep and script, not judgment"). Emits site lists + counts to
# migration/inventory-sites/. The inventory is complete when every site in
# these lists has a row in migration/inventory.tsv.
#
# M1 port surface: lib/dotgen (16 .c) + lib/pack (2 .c) of the reference tree.
set -euo pipefail
ROOT="${1:-/home/nzinfo/src.svg/graphviz-16.1.0/lib}"
OUT="$(cd "$(dirname "$0")" && pwd)/inventory-sites"
mkdir -p "$OUT"

cd "$ROOT"

GFILES=(dotgen/*.c dotgen/*.h)
PFILES=(pack/*.c pack/*.h)
ALL=("${GFILES[@]}" "${PFILES[@]}")

# 1. Record-macro sites: every ND_/GD_/ED_ use, per file (emit-surface vs
#    engine-local classification happens per macro in inventory.tsv).
grep -oHE '\b(N|E|G)D_[a-zA-Z_0-9]+\b' "${ALL[@]}" 2>/dev/null \
  | sed 's/:\s*/\t/' | sort -u > "$OUT/macro-sites.tsv" || true
cut -f2 "$OUT/macro-sites.tsv" | sort | uniq -c | sort -rn \
  | awk '{print $2"\t"$1}' > "$OUT/macro-count.tsv"

# 2. Static variables (mutable file-scope state — the C cross-call scratch
#    Rust must relocate): declarations that are not function definitions.
#    Pattern is POSIX-ERE (no \s / \] bracket escapes — GNU grep vs ugrep
#    disagree on those; this form matches both).
grep -nE '^static [A-Za-z_][A-Za-z_0-9 *]*[]a-zA-Z_0-9]+([[:space:]]*=[^;]*)?;' "${ALL[@]}" 2>/dev/null \
  | grep -vF '(' > "$OUT/static-vars.txt" || true

# 3. Allocation/precondition guards: NULL-sentinel returns in the surface
#    (classified allocation-guard vs precondition-guard per row in the
#    inventory — RULEBOOK §2 error-recovery rule).
grep -nE 'return[ ]+(NULL|0|-1);|return[ ]+\(.*\)?[ ]*-?1;' dotgen/*.c pack/*.c 2>/dev/null \
  | grep -vE '^\s*$' > "$OUT/guard-returns.txt" || true

# 4. Integer-division / truncation sites (int vs double mixing; ND_rank is
#    int — C truncation semantics must survive).
grep -nE '(int|double)[ ]+[a-z_]+[ ]*=.*[/][^/]|/ 2;|/2;' dotgen/*.c pack/*.c 2>/dev/null \
  > "$OUT/int-div-sites.txt" || true

# 5. Intrusive-list walks whose ORDER is observable (for loops over next/
#    prev/in/out chains and rank v[] arrays — each pins a Vec-order rule).
#    Two stages: any for-line mentioning a walk token (call or bare form).
grep -nE '\bfor[[:space:]]*\(' dotgen/*.c pack/*.c 2>/dev/null \
  | grep -E 'ND_next|ND_prev|->next|->prev|\.list\[' \
  > "$OUT/list-walks.txt" || true

wc -l "$OUT"/*.tsv "$OUT"/*.txt
