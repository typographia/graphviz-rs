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

# P5: every opt-in layout engine must remain independently buildable from core
# (and not leak into default/full engine lists).
cargo check -p graphviz-rs --no-default-features --features core,layout-force
cargo check -p graphviz-rs --no-default-features --features core,layout-tree
cargo check -p graphviz-rs --no-default-features --features core,layout-structured
cargo check -p graphviz-rs --no-default-features --features core,layout-layered
cargo check -p graphviz-rs --no-default-features --features core,layout-elk-layered
cargo check -p graphviz-rs --no-default-features --features core,layout-dagre
cargo check -p graphviz-rs --no-default-features --features core,layout-elk-pack
cargo check -p graphviz-rs --no-default-features --features core,layout-elk-graph
cargo check -p graphviz-rs --no-default-features --features core,layout-tala
cargo check -p graphviz-rs --no-default-features --features core,layout-near
cargo check -p graphviz-rs --no-default-features --features core,layout-sequence2
cargo check -p graphviz-rs --no-default-features --features core,layout-d2-ports
cargo check -p graphviz-rs --no-default-features --features core,layout-dot,layout-neato,layout-fdp,layout-twopi,layout-osage,layout-force,layout-tree,layout-structured,layout-layered,layout-elk-layered,layout-dagre,layout-elk-pack,layout-elk-graph,layout-tala,layout-near,layout-sequence2,layout-d2-ports
