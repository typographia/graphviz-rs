#!/usr/bin/env bash
# G-T2I-13 gate: verify the committed DOT + Mermaid generated tables are
# byte-identical to regenerating from their declarative grammars, and run
# generator + generated parser + frontend tests (offline, no runtime grammar
# reads).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

cargo run -q -p parser-gen -- \
  --grammar tools/parser-gen/grammars/dot.gram \
  --out graphviz/src/dot_syntax_gen.rs --check
cargo run -q -p parser-gen -- \
  --grammar tools/parser-gen/grammars/mermaid.gram \
  --out graphviz/src/mermaid_syntax_gen.rs --check
cargo test -q -p parser-gen
cargo test -q -p graphviz-rs --test parser_generation
cargo test -q -p graphviz-rs --features text-mermaid --test parser_generation
cargo test -q -p graphviz-rs --test dot_frontend
cargo test -q -p graphviz-rs --features text-mermaid --test mermaid_frontend
