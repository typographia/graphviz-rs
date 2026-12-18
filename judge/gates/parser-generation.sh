#!/usr/bin/env bash
# G-T2I-13 gate: verify the committed DOT generated tables are byte-identical to
# regenerating from the declarative grammar, and run generator + generated parser
# + DOT frontend tests (offline, no runtime grammar reads).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

cargo run -q -p parser-gen -- \
  --grammar tools/parser-gen/grammars/dot.gram \
  --out graphviz/src/dot_syntax_gen.rs --check
cargo test -q -p parser-gen
cargo test -q -p graphviz-rs --test parser_generation
cargo test -q -p graphviz-rs --test dot_frontend
