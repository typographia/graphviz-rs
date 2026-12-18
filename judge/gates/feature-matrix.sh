#!/usr/bin/env bash
# Feature-split guard: core/dot/extra-render/full combos, every opt-in layout
# engine feature, and the opt-in-only combinations stay buildable.  The
# opt-in layout features must stay out of the default `full` feature list.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
# Base Graphviz split.
cargo check -q -p graphviz-rs --no-default-features --features core
cargo check -q -p graphviz-rs --no-default-features --features core,layout-dot
cargo check -q -p graphviz-rs --no-default-features --features core,layout-dot,render-extra
cargo check -q -p graphviz-rs --no-default-features --features core,layout-dot,layout-neato,layout-fdp,layout-sfdp,layout-twopi,layout-circo,layout-osage,layout-patchwork,render-extra
# Each opt-in layout feature must build on top of core alone (its manifest
# dependencies pull in layout-neato / layout-dot as needed).
OPT_IN_LAYOUTS=(
  layout-force
  layout-tree
  layout-structured
  layout-layered
  layout-elk-layered
  layout-dagre
  layout-elk-pack
  layout-elk-graph
  layout-tala
  layout-sequence2
  layout-d2-ports
  layout-near
  layout-stress-extra
  layout-tree-extra
  layout-treemap-extra
  layout-fm3
)
for f in "${OPT_IN_LAYOUTS[@]}"; do
  cargo check -q -p graphviz-rs --no-default-features --features "core,$f"
done
# Representative engine-family combinations used by the oracle corpus.
cargo check -q -p graphviz-rs --no-default-features --features core,layout-dot,layout-tala
cargo check -q -p graphviz-rs --no-default-features --features core,layout-neato,layout-structured,layout-near
cargo check -q -p graphviz-rs --no-default-features --features core,layout-neato,layout-sequence2,layout-d2-ports
cargo check -q -p graphviz-rs --no-default-features --features core,layout-dot,layout-layered,layout-elk-layered,layout-dagre
cargo check -q -p graphviz-rs --no-default-features --features core,layout-neato,layout-elk-pack,layout-elk-graph
cargo check -q -p graphviz-rs --no-default-features --features core,layout-neato,layout-force,layout-tree
cargo check -q -p graphviz-rs --no-default-features --features core,layout-neato,layout-stress-extra,layout-tree-extra,layout-treemap-extra,layout-fm3
# All opt-in engines together (without default full).
ALL_OPT_IN="core,layout-dot,layout-neato,layout-fdp,layout-sfdp,layout-twopi,layout-circo,layout-osage,layout-patchwork,layout-force,layout-tree,layout-structured,layout-layered,layout-elk-layered,layout-dagre,layout-elk-pack,layout-elk-graph,layout-tala,layout-sequence2,layout-d2-ports,layout-near,layout-stress-extra,layout-tree-extra,layout-treemap-extra,layout-fm3"
cargo check -q -p graphviz-rs --no-default-features --features "$ALL_OPT_IN"
# Opt-in text2ir frontend features (library-only, zero extra deps) build on
# core alone and stay out of default/full; default wasm/core lists unchanged.
cargo check -q -p graphviz-rs --no-default-features --features core,text-plantuml
cargo check -q -p graphviz-rs --no-default-features --features core,text-mermaid
cargo check -q -p graphviz-rs --no-default-features --features core,text-paperdraw
cargo check -q -p graphviz-rs --no-default-features --features core,text-plantuml,text-mermaid
cargo check -q -p graphviz-rs --no-default-features --features core,text-plantuml,text-mermaid,text-paperdraw
python3 -m json.tool >/dev/null <<'JSON'
{}
JSON
python3 -c "
import json, subprocess, sys
meta = json.loads(subprocess.check_output(['cargo', 'metadata', '--no-deps', '--format-version', '1']))
pkg = next(p for p in meta['packages'] if p['name'] == 'graphviz-rs')
features = pkg['features']
full = set(features.get('full', []))
default = set(features.get('default', []))
text_features = {'text-plantuml', 'text-mermaid', 'text-paperdraw'}
missing = sorted(text_features - set(features))
if missing:
    sys.exit(f'feature-matrix: opt-in text features missing: {missing}')
leaked = sorted(text_features & (full | default))
if leaked:
    sys.exit(f'opt-in text features leaked into default/full: {leaked}')
print('feature-matrix: opt-in text2ir features core-only, excluded from default/full')
"
# Web core still builds without layout engines.
cargo check -q -p graphviz-rs-web --no-default-features --features core
# Default `full` and `default` must not pull in opt-in layout engines.
python3 - "${OPT_IN_LAYOUTS[@]}" <<'PY'
import json, subprocess, sys
opt_in = set(sys.argv[1:])
meta = json.loads(subprocess.check_output(['cargo', 'metadata', '--no-deps', '--format-version', '1']))
pkg = next(p for p in meta['packages'] if p['name'] == 'graphviz-rs')
features = pkg['features']
full = set(features.get('full', []))
default = set(features.get('default', []))
leaked = sorted((opt_in & full) | (opt_in & default))
if leaked:
    sys.exit(f'opt-in layout features leaked into default/full: {leaked}')
for opt_in_extra in ('text-plantuml', 'text-mermaid', 'text-paperdraw'):
    if opt_in_extra in full or opt_in_extra in default:
        sys.exit(f'opt-in feature {opt_in_extra} leaked into default/full')
if default != {'full'}:
    sys.exit(f'default feature expected to be ["full"], got {sorted(default)}')
print(f'feature-matrix: default/full exclude {len(opt_in)} opt-in layout features')
PY
echo "feature-matrix: ok"
