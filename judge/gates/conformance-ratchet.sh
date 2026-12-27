#!/usr/bin/env bash
# Conformance ratchet gate (T-133): parse acceptance (and pixel matches when
# measured) may never decrease against conformance-baseline.json.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
BASELINE="$ROOT/conformance-baseline.json"
PIXEL=0
UPDATE=0
while [ $# -gt 0 ]; do
  case "$1" in
    --pixel) PIXEL=1; shift ;;
    --update-baseline) UPDATE=1; shift ;;
    *) echo "conformance-ratchet: unknown argument $1" >&2; exit 2 ;;
  esac
done
ARGS=(--no-pixel)
[ "$PIXEL" = 1 ] && ARGS=()
python3 tools/conformance/run.py "${ARGS[@]}" >/tmp/conformance-ratchet.log 2>&1 || {
  cat /tmp/conformance-ratchet.log >&2
  echo "conformance-ratchet: harness failed" >&2
  exit 1
}
python3 - "$BASELINE" "$UPDATE" <<'PY'
import json
import sys

baseline_path, update = sys.argv[1:3]
update = update == "1"
report = json.load(open("target/conformance/report.json", encoding="utf-8"))
try:
    baseline = json.load(open(baseline_path, encoding="utf-8"))
except FileNotFoundError:
    baseline = {"dialects": {}}
dialects = baseline.setdefault("dialects", {})
families_base = baseline.setdefault("families", {})
failures = []
for name, row in report.items():
    base = dialects.setdefault(name, {})
    parse_ok = int(row.get("parse_ok", 0))
    parse_total = int(row.get("parse_total", 0))
    pixel_ok = int(row.get("pixel_ok", 0))
    if update:
        base["parse_total"] = max(int(base.get("parse_total", 0)), parse_total)
        base["parse_ok"] = max(int(base.get("parse_ok", 0)), parse_ok)
        base["pixel_ok"] = max(int(base.get("pixel_ok", 0)), pixel_ok)
    else:
        if parse_total < int(base.get("parse_total", 0)):
            failures.append(f"{name}: parse corpus shrank {parse_total} < {base.get('parse_total')}")
        if parse_ok < int(base.get("parse_ok", 0)):
            failures.append(f"{name}: parse_ok {parse_ok} < baseline {base.get('parse_ok')}")
        if row.get("pixel_total", 0) and pixel_ok < int(base.get("pixel_ok", 0)):
            failures.append(f"{name}: pixel_ok {pixel_ok} < baseline {base.get('pixel_ok')}")
    fam_report = row.get("families", {})
    fam_base = families_base.setdefault(name, {}) if update or name in families_base else {}
    if update:
        for fam, frow in fam_report.items():
            entry = fam_base.setdefault(fam, {})
            # Family totals follow the current scene classification; a
            # reviewed `--update-baseline` may move fixtures between families.
            entry["parse_total"] = int(frow.get("parse_total", 0))
            entry["parse_ok"] = int(frow.get("parse_ok", 0))
            if frow.get("pixel_total", 0):
                entry["pixel_ok"] = int(frow.get("pixel_ok", 0))
    else:
        for fam, frow in sorted(fam_report.items()):
            entry = fam_base.get(fam)
            if not entry:
                continue
            if int(frow.get("parse_ok", 0)) < int(entry.get("parse_ok", 0)):
                failures.append(
                    f"{name}/{fam}: parse_ok {frow.get('parse_ok', 0)} < baseline {entry.get('parse_ok')}"
                )
            if (
                frow.get("pixel_total", 0)
                and int(frow.get("pixel_ok", 0)) < int(entry.get("pixel_ok", 0))
            ):
                failures.append(
                    f"{name}/{fam}: pixel_ok {frow.get('pixel_ok', 0)} < baseline {entry.get('pixel_ok')}"
                )
        if row.get("pixel_total", 0):
            for fam, entry in sorted(fam_base.items()):
                if int(entry.get("pixel_ok", 0)) > 0 and fam not in fam_report:
                    failures.append(f"{name}/{fam}: capability family disappeared from report")
    print(
        f"{name}: parse {parse_ok}/{parse_total}, pixel {pixel_ok}/{row.get('pixel_total', 0)}"
    )
    for fam, frow in sorted(fam_report.items()):
        print(
            f"  {name}/{fam}: parse {frow.get('parse_ok', 0)}/{frow.get('parse_total', 0)}, "
            f"pixel {frow.get('pixel_ok', 0)}/{frow.get('pixel_total', 0)}"
        )
if update:
    json.dump(baseline, open(baseline_path, "w", encoding="utf-8"), indent=2)
    open(baseline_path, "a").write("\n")
    print(f"conformance-ratchet: updated {baseline_path}")
elif failures:
    for failure in failures:
        print(f"conformance-ratchet: FAIL: {failure}", file=sys.stderr)
    sys.exit(1)
else:
    print("conformance-ratchet: ok")
PY
