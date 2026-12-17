#!/usr/bin/env bash
# Drawing IR checks: run crate tests and (when llvm-tblgen is available) verify
# the committed schema_gen.rs matches the TableGen definitions.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
cargo test -p drawing-ir
if command -v llvm-tblgen >/dev/null 2>&1; then
  cargo run -p drawing-ir-tblgen -- \
    --td crates/drawing-ir/defs/ir.td \
    --out crates/drawing-ir/src/schema_gen.rs --check
else
  echo "ir-schema: llvm-tblgen not found; skipping TableGen drift check"
fi
