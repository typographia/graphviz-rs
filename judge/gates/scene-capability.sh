#!/usr/bin/env bash
# Scene/capability gate (T-155): every scene family observed by the
# conformance corpus must be backed by a registered layout plugin, style
# resolver, and shared emitter.  Runs the capability integration tests and a
# parse-only conformance pass so it does not depend on pixel baselines.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
OUT="$ROOT/target/conformance-capability"
FEATURES="text-plantuml,text-mermaid,text-d2"
cargo test -q -p graphviz-rs --test scene_capability --test dialect_style_audit \
  --features "$FEATURES" >/tmp/scene-capability-tests.log 2>&1 || {
  cat /tmp/scene-capability-tests.log >&2
  echo "scene-capability: integration tests failed" >&2
  exit 1
}
python3 tools/conformance/run.py --no-pixel --out "$OUT" \
  >/tmp/scene-capability-conformance.log 2>&1 || {
  cat /tmp/scene-capability-conformance.log >&2
  echo "scene-capability: conformance report failed" >&2
  exit 1
}
python3 - "$OUT/capabilities.json" "$OUT/report.json" <<'PY'
import json
import sys

capabilities_path, report_path = sys.argv[1:3]
capabilities = json.load(open(capabilities_path, encoding="utf-8"))
report = json.load(open(report_path, encoding="utf-8"))
failures = []
if capabilities.get("schema") != 1:
    failures.append("capabilities.json schema is not 1")
required = [
    "layout_plugin",
    "layout_status",
    "layout_invariant",
    "style_resolver",
    "emitter",
]
registered = capabilities.get("registered", {})
observed = capabilities.get("observed", {})
for dialect, families in capabilities.get("unregistered", {}).items():
    if families:
        failures.append(f"{dialect}: unregistered scene families {families}")
for entry in capabilities.get("incomplete", []):
    failures.append(
        f"{entry.get('dialect')}/{entry.get('family')}: missing {entry.get('field')}"
    )
for dialect, families in sorted(registered.items()):
    if dialect in ("plantuml", "mermaid", "d2") and not families:
        failures.append(f"{dialect}: empty capability registry")
    for family, capability in sorted(families.items()):
        for field in required:
            if not str(capability.get(field, "")).strip():
                failures.append(f"{dialect}/{family}: empty {field}")
        status = capability.get("layout_status")
        if status not in ("migration_shim", "native"):
            failures.append(f"{dialect}/{family}: unknown layout_status {status!r}")
for dialect, row in sorted(report.items()):
    families = row.get("families", {})
    if not families:
        continue
    known = registered.get(dialect, {})
    for family, frow in sorted(families.items()):
        if family not in known:
            failures.append(f"{dialect}/{family}: observed in conformance but unregistered")
        if int(frow.get("parse_total", 0)) <= 0:
            failures.append(f"{dialect}/{family}: empty parse corpus")
        print(
            f"{dialect}/{family}: parse {frow.get('parse_ok', 0)}/{frow.get('parse_total', 0)}; "
            f"layout={known.get(family, {}).get('layout_plugin', 'missing')}; "
            f"style={known.get(family, {}).get('style_resolver', 'missing')}; "
            f"emitter={known.get(family, {}).get('emitter', 'missing')}"
        )
if failures:
    for failure in failures:
        print(f"scene-capability: FAIL: {failure}", file=sys.stderr)
    sys.exit(1)
print("scene-capability: ok")
PY
