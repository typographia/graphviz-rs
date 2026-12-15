#!/usr/bin/env bash
# corpus-perf generation + correctness lane — T9 Phase A (perf-brief 2026-09-30).
#
# Strictly additive: never touches corpus.list, the 87-file corpus/, the
# existing golden/ tree, or generate_corpus.sh outputs.  corpus-perf/ is a
# SIBLING of corpus/ on purpose — corpus.list is built with a RECURSIVE
# `find corpus -name '*.gv'`, so anything under corpus/ would silently join
# the 87-count and pay 7 goldens x multi-second each on every ci.sh pass.
#
# Usage:
#   ./generate_corpus_perf.sh              # regenerate sources + determinism
#                                          # assert (two runs, byte-compared;
#                                          # also against the committed .gv)
#   ./generate_corpus_perf.sh --golden-only
#                                          # (re)build golden/ from the C
#                                          # reference — corpus-perf uses the
#                                          # post-M1 lane: plain `-Tsvg` and
#                                          # `-Tcanon` (the old golden/svg/
#                                          # files are `-Knop1 -Tsvg`; this
#                                          # differs BY DESIGN — the dot
#                                          # engine is the product now)
#   ./generate_corpus_perf.sh --check      # our release dot over the perf
#                                          # corpus, byte-compare vs golden/;
#                                          # per-file OK/DRIFT, exit != 0 on
#                                          # any drift
#
# Prerequisite for --golden-only: cross-validate/ref-root/bin/dot (16.1.0).
# --check resolves our binary from target/perf/dot then target/release/dot
# (override with DOT_RS=/path/to/dot).
#
# Golden files are GITIGNORED (regenerable); the .gv sources are committed.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF_ROOT="$(readlink -f "$HERE/ref-root")"
PERF="$HERE/corpus-perf"
GOLDEN="$PERF/golden"
REF="$REF_ROOT/bin/dot"
PY="$PERF/gen_corpus_perf.py"

# Our dot: perf profile first (T9 gate profile), release (wasm size profile)
# second, DOT_RS always wins.
ours_dot() {
  if [ -n "${DOT_RS:-}" ]; then printf '%s' "$DOT_RS"; return; fi
  for c in "$HERE/../target/perf/dot" "$HERE/../target/release/dot"; do
    if [ -x "$c" ]; then printf '%s' "$c"; return; fi
  done
  echo "ERROR: no our-dot found (build one: cargo build --profile perf -p graphviz-rs)" >&2
  return 1
}

die() { echo "ERROR: $*" >&2; exit 1; }

# ---------------------------------------------------------------- determinism
gen_and_assert() {
  local a b f
  a="$(mktemp -d /tmp/corpus-perf-a.XXXXXX)"
  b="$(mktemp -d /tmp/corpus-perf-b.XXXXXX)"
  python3 "$PY" --out "$a" > /dev/null
  python3 "$PY" --out "$b" > /dev/null
  if ! diff -r "$a" "$b" > /dev/null; then
    echo "DETERMINISM DRIFT: two generator runs differ (this is a bug in" >&2
    echo "gen_corpus_perf.py — fixed seeds/no clock is the contract):" >&2
    diff -r "$a" "$b" | head -20 >&2
    exit 1
  fi
  local missing=0
  for f in "$a"/*.gv; do
    local stem
    stem="$(basename "$f")"
    if [ ! -f "$PERF/$stem" ]; then
      echo "note: $stem not yet committed — copying generator output" >&2
      cp "$f" "$PERF/$stem"
      missing=$((missing + 1))
      continue
    fi
    if ! cmp -s "$f" "$PERF/$stem"; then
      echo "SOURCE DRIFT: committed corpus-perf/$stem differs from the" >&2
      echo "generator output.  If the generator change is intentional," >&2
      echo "review the diff and re-commit the regenerated source; if not," >&2
      echo "the generator was broken." >&2
      diff "$PERF/$stem" "$f" | head -10 >&2
      exit 1
    fi
  done
  rm -rf "$a" "$b"
  echo "determinism: OK (2 runs byte-identical, committed sources match)"
}

# ------------------------------------------------------------------- goldens
gen_golden() {
  [ -x "$REF" ] || die "reference dot missing at $REF (bash cross-validate/build-ref.sh)"
  mkdir -p "$GOLDEN/svg" "$GOLDEN/canon"
  find "$GOLDEN/svg" "$GOLDEN/canon" -maxdepth 1 -type f -delete
  local n=0
  local f base
  for f in "$PERF"/*.gv; do
    base="$(basename "$f" .gv)"
    # 失败即不落盘 — same convention as generate_corpus.sh.
    "$REF" -Tsvg   -o "$GOLDEN/svg/$base.svg.tmp"   "$f" || die "ref -Tsvg failed on $base"
    "$REF" -Tcanon -o "$GOLDEN/canon/$base.canon.tmp" "$f" || die "ref -Tcanon failed on $base"
    mv "$GOLDEN/svg/$base.svg.tmp"     "$GOLDEN/svg/$base.svg"
    mv "$GOLDEN/canon/$base.canon.tmp" "$GOLDEN/canon/$base.canon"
    n=$((n + 1))
  done
  {
    echo "# corpus-perf/golden/_meta.txt — by cross-validate/generate_corpus_perf.sh"
    echo "anchor: graphviz 16.1.0 @ e41c710710be080ad37af1b51c6e2f8beffa9ee5"
    echo "ref-version: $("$REF" -V 2>&1)"
    echo "flags: -Tsvg + -Tcanon (post-M1 lane; no nop variants)"
    echo "corpus: $n"
  } > "$GOLDEN/_meta.txt"
  echo "golden: svg=$n canon=$n -> corpus-perf/golden/ (gitignored)"
}

# -------------------------------------------------------------------- check
run_check() {
  local ours
  ours="$(ours_dot)" || exit 1
  [ -d "$GOLDEN/svg" ] || die "no goldens — run: $0 --golden-only"
  local fail=0 n=0
  local f base
  printf 'check (%s vs golden):\n' "$ours"
  for f in "$PERF"/*.gv; do
    base="$(basename "$f" .gv)"
    n=$((n + 1))
    local ok=1
    "$ours" -Tsvg   -o "/tmp/corpus-perf-check-$base.svg"   "$f" 2> "/tmp/corpus-perf-check-$base.err" \
      || { echo "  $base: RUN-FAIL(svg) rc=$?"; fail=$((fail + 1)); continue; }
    if ! cmp -s "/tmp/corpus-perf-check-$base.svg" "$GOLDEN/svg/$base.svg"; then
      echo "  $base: DRIFT(svg)"
      ok=0
    fi
    "$ours" -Tcanon -o "/tmp/corpus-perf-check-$base.canon" "$f" 2>> "/tmp/corpus-perf-check-$base.err" \
      || { echo "  $base: RUN-FAIL(canon) rc=$?"; fail=$((fail + 1)); continue; }
    if ! cmp -s "/tmp/corpus-perf-check-$base.canon" "$GOLDEN/canon/$base.canon"; then
      echo "  $base: DRIFT(canon)"
      ok=0
    fi
    if [ "$ok" -eq 1 ]; then echo "  $base: OK"; else fail=$((fail + 1)); fi
    rm -f "/tmp/corpus-perf-check-$base.err"
  done
  if [ "$fail" -gt 0 ]; then
    echo "perf-corpus check: $((n - fail))/$n OK, $fail DRIFT/FAIL" >&2
    exit 1
  fi
  echo "perf-corpus check: $n/$n OK (byte-exact svg + canon)"
}

case "${1:-}" in
  "")             gen_and_assert ;;
  --golden-only)  gen_golden ;;
  --check)        run_check ;;
  --all)          gen_and_assert && gen_golden ;;
  *) die "usage: $0 [--golden-only|--check|--all]" ;;
esac
