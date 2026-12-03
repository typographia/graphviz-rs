#!/usr/bin/env bash
# cross-validate/ci.sh — the M0 CI chain, one entry point.
#
#   1. C reference build (cached: skipped when ref-root/bin/dot already runs)
#   2. golden regeneration (cached: generate_corpus.sh skips existing goldens
#      unless --golden-only is forced; pass FORCE=1 to regenerate)
#   3. the full test suite, debug and release
#   4. the wasm build (wasm32-unknown-unknown, debug + release) and the wasm
#      artifact sizes logged for the M3 budget (no threshold enforced yet)
#
# Usage: bash cross-validate/ci.sh
# Env:   FORCE=1          regenerate goldens even if present
#        SKIP_REF_BUILD=1 assume ref-root/bin/dot works (offline)
#        SKIP_WASM=1      skip the wasm leg (no wasm32 target installed)
#        SKIP_PERF_LINT=1 skip the perf-lint ratchet gate (needs the
#                         tools/rust-perf-lint submodule initialized)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
REF="$HERE/ref-root/bin/dot"

log() { printf '\n=== ci: %s\n' "$*"; }

# ---------------------------------------------------------------- 1. ref build
log "C reference build"
if [ -x "$REF" ] && [ -z "${FORCE:-}" ]; then
  log "cached: $REF ($("$REF" -V 2>&1))"
elif [ -n "${SKIP_REF_BUILD:-}" ]; then
  log "SKIP_REF_BUILD=1 and no working ref-root/bin/dot — golden legs will skip"
else
  bash "$HERE/build-ref.sh"
  log "built: $REF ($("$REF" -V 2>&1))"
fi

# ---------------------------------------------------------------- 2. goldens
log "golden regeneration"
if [ -n "${FORCE:-}" ] || [ -z "${SKIP_REF_BUILD:-}" ]; then
  # full run: also re-verifies the corpus inventory (corpus.list) against the
  # reference; cheap when every golden is already on disk
  bash "$HERE/generate_corpus.sh" --golden-only
else
  log "SKIP_REF_BUILD=1 — keeping whatever goldens are on disk"
fi

# ---------------------------------------------------------------- 3. tests
log "test suite (debug)"
(cd "$ROOT" && cargo test -p graphviz-rs)
log "test suite (web crate, native path of the wasm binding)"
(cd "$ROOT" && cargo test -p graphviz-rs-web)
log "test suite (release)"
(cd "$ROOT" && cargo test -p graphviz-rs --release)

# ---------------------------------------------------------------- 4. wasm
if [ -n "${SKIP_WASM:-}" ]; then
  log "SKIP_WASM=1 — wasm leg skipped"
else
  log "wasm build (wasm32-unknown-unknown)"
  (cd "$ROOT" && cargo build -p graphviz-rs-web --target wasm32-unknown-unknown)
  (cd "$ROOT" && cargo build -p graphviz-rs-web --release --target wasm32-unknown-unknown)
  log "wasm artifact sizes (budget: WASM_BUDGET, default 2 621 440 bytes)"
  find "$ROOT/target/wasm32-unknown-unknown" -name '*.wasm' -printf '%10s  %p\n' | sort -k2
  # The release wasm is the shipped artifact; the debug build is not bounded
  # (it carries DWARF).  1.0.0 ships 2 127 484 bytes.
  WASM_BUDGET="${WASM_BUDGET:-2621440}"
  WASM_REL="$ROOT/target/wasm32-unknown-unknown/release/graphviz_rs_web.wasm"
  if [ -f "$WASM_REL" ]; then
    WASM_SIZE="$(stat -c %s "$WASM_REL")"
    log "release wasm: $WASM_SIZE bytes / budget $WASM_BUDGET"
    if [ "$WASM_SIZE" -gt "$WASM_BUDGET" ]; then
      echo "ci: release wasm exceeds the size budget ($WASM_SIZE > $WASM_BUDGET)" >&2
      exit 1
    fi
  fi
  # wasm-pack produces the JS glue the browser embeds; run when present and
  # log the packed size as well (web/pkg*/ is gitignored build output)
  if command -v wasm-pack >/dev/null 2>&1; then
    log "wasm-pack build (release)"
    (cd "$ROOT/web" && wasm-pack build --release --target web --out-dir pkg)
    find "$ROOT/web/pkg" -maxdepth 1 -name '*.wasm' -printf '%10s  %p\n' || true
  else
    log "wasm-pack not installed — skipping the packed artifact"
  fi
fi

# ---------------------------------------------------------------- 5. perf-lint gate
if [ -n "${SKIP_PERF_LINT:-}" ]; then
  log "SKIP_PERF_LINT=1 — perf-lint gate skipped"
else
  # L2 AST ratchet (tools/rust-perf-lint submodule): new violations or
  # suppressions beyond perf-lint-baseline.json fail.  L1 strict clippy
  # stays report-only until its burndown wave; the existing clippy leg
  # above already enforces -D warnings at workspace level.
  # The policy guard compares policy files against the merge-base; the
  # first introduction of a policy file is a feature, not drift.
  log "perf-lint gate (L2 enforce, strict ratchet)"
  bash "$HERE/../judge/gates/perf-lint.sh" --mode enforce --tier strict --skip-clippy --baseline "$ROOT/perf-lint-baseline.json"
fi

log "done"
