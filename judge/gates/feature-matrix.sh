#!/usr/bin/env bash
# Feature-split guard for Phase 1: core/dot/extra-render/full combos stay buildable.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
cargo check -p graphviz-rs --no-default-features --features core
cargo check -p graphviz-rs --no-default-features --features core,layout-dot
cargo check -p graphviz-rs --no-default-features --features core,layout-dot,render-extra
cargo check -p graphviz-rs --no-default-features --features core,layout-dot,layout-neato,layout-fdp,layout-sfdp,layout-twopi,layout-circo,layout-osage,layout-patchwork,render-extra
cargo check -p graphviz-rs-web --no-default-features --features core
