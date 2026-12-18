#!/usr/bin/env bash
# Drawing IR checks: run crate tests, Allium coverage specs, and (when tools are
# available) verify the committed schema_gen.rs matches TableGen definitions.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
cargo test -p drawing-ir
TBLGEN="${LLVM_TBLGEN:-}"
if [ -z "$TBLGEN" ] && command -v llvm-tblgen >/dev/null 2>&1; then
  TBLGEN="$(command -v llvm-tblgen)"
fi
if [ -z "$TBLGEN" ]; then
  for cand in /usr/lib/llvm-*/bin/llvm-tblgen /usr/local/opt/llvm/bin/llvm-tblgen; do
    if [ -x "$cand" ]; then
      TBLGEN="$cand"
      break
    fi
  done
fi
if [ -n "$TBLGEN" ]; then
  echo "ir-schema: checking TableGen drift with $TBLGEN"
  LLVM_TBLGEN="$TBLGEN" cargo run -q -p drawing-ir-tblgen -- \
    --td crates/drawing-ir/defs/ir.td \
    --out crates/drawing-ir/src/schema_gen.rs --check
else
  echo "ir-schema: llvm-tblgen not found; skipping TableGen drift check"
fi
if command -v allium >/dev/null 2>&1; then
  allium check crates/drawing-ir/specs
  allium analyse crates/drawing-ir/specs
  OPM_SPECS="${SRC_OPM_SPECS:-../../src.opm/specs}"
  if [ -d "$OPM_SPECS" ]; then
    allium check "$OPM_SPECS"
    allium analyse "$OPM_SPECS"
  else
    echo "ir-schema: $OPM_SPECS not found; skipping src.opm Allium specs"
  fi
else
  echo "ir-schema: allium CLI not found; skipping Allium spec check"
fi
