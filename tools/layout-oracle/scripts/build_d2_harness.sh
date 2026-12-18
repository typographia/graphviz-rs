#!/usr/bin/env bash
# Build the pinned Go d2 harness against the local D2 reference checkout.
#
# D2_REF defaults to /home/nzinfo/gv-rs-work/ref/d2 and must be at the pinned
# commit.  The go.mod in go/d2-harness pins dependencies (go.sum checked in);
# the script copies the module to a temp dir, adds the local replace, and
# builds offline when the Go module cache is populated (GOPROXY=off default;
# override GOPROXY=https://proxy.golang.org if you need to warm the cache).
# Usage: build_d2_harness.sh [--out PATH]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PINNED="3c8f51c680eb46ef77df3c001bdef6d8070c4fb7"
D2_REF="${D2_REF:-/home/nzinfo/gv-rs-work/ref/d2}"
OUT="${D2_HARNESS_BIN:-$ROOT/.cache/d2-harness}"
if [ "${1:-}" = "--out" ]; then OUT="$2"; fi
if [ ! -d "$D2_REF/.git" ] && [ ! -f "$D2_REF/.git" ]; then
  echo "build_d2_harness: D2_REF is not a git checkout: $D2_REF" >&2
  echo "set D2_REF to d2 commit $PINNED" >&2
  exit 2
fi
HEAD="$(git -C "$D2_REF" rev-parse HEAD)"
if [ "$HEAD" != "$PINNED" ] && [ "${ORACLE_ALLOW_D2_REV:-0}" != "1" ]; then
  echo "build_d2_harness: D2_REF HEAD $HEAD != pinned $PINNED" >&2
  echo "checkout the pinned commit or set ORACLE_ALLOW_D2_REV=1 to override" >&2
  exit 2
fi
mkdir -p "$(dirname "$OUT")"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
cp "$ROOT/go/d2-harness/go.mod" "$ROOT/go/d2-harness/go.sum" "$ROOT/go/d2-harness/main.go" "$TMP/"
(
  cd "$TMP"
  go mod edit -replace "github.com/d2lang/d2=$D2_REF"
  GOFLAGS=-mod=mod GOPROXY="${GOPROXY:-off}" go build -trimpath -o "$OUT" .
)
echo "$OUT"
