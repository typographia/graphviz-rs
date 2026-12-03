#!/usr/bin/env bash
# judge/lint-census: clippy warning census for the workspace (L1 burndown tracker)
#
# Runs the rust-perf-lint STRICT clippy profile over the strict-tier packages
# — the same CLIPPY_CONF_DIR + flag list the gate would enforce, with -D
# rewritten to -W so the census observes without failing — and tallies every
# diagnostic by (lint code, file:line, message).  Exit 0 iff clippy ran;
# "总计: N" is the number of distinct (code, file, line, message) rows.
#
# This is the L1 burndown baseline tracker: the strict profile's present-state
# census (after the host's perf-lint.toml exclusion rulings) is recorded in
# docs/PERF-TOOLBOX.md §1 (396 distinct as of 2026-12-03, down from 1276
# pre-exclusion).  The wave that clears them upgrades the gate to full
# enforce; re-run this before/after each burndown batch to track progress
# toward clippy-zero.
#
# Flag list and package set are extracted from the pinned submodule and
# perf-lint.toml (no local copy to drift):
#   flags    <- CLIPPY_STRICT_FLAGS in tools/rust-perf-lint/scripts/perf-lint.sh
#   packages <- perf-lint.toml [clippy] strict_packages, via
#               perf-lint --print-clippy-packages strict (same as the gate)
set -euo pipefail
cd "$(dirname "$0")/.."

SUBMODULE=tools/rust-perf-lint
if [[ ! -f "$SUBMODULE/scripts/perf-lint.sh" ]]; then
    echo "error: submodule tools/rust-perf-lint is not initialized." >&2
    echo "run: git submodule update --init --recursive tools/rust-perf-lint" >&2
    exit 2
fi

# Extract each flag as its OWN argv token: `-W clippy::perf` must reach
# rustc as two words (a single token with an internal space makes rustc
# parse the tool name as " clippy" → E0602 ×35).  The gate's own array
# literal gets this for free via word splitting; a line-based mapfile does
# not — hence the space→newline split.
mapfile -t RAWFLAGS < <(sed -n '/^CLIPPY_STRICT_FLAGS=(/,/^)/p' "$SUBMODULE/scripts/perf-lint.sh" \
    | grep -oE -- '-D clippy::[a-z_]+' \
    | sed 's/^-D /-W /' \
    | tr ' ' '\n' \
    | grep -v '^$')
if [[ ${#RAWFLAGS[@]} -eq 0 ]]; then
    echo "error: could not extract CLIPPY_STRICT_FLAGS from $SUBMODULE/scripts/perf-lint.sh" >&2
    exit 2
fi

# Apply the host's false-positive rulings (perf-lint.toml
# [clippy] strict_excluded_lints) so the census surface equals the gate
# surface. An excluded lint becomes `-A <lint>` rather than being dropped:
# clippy's disallowed_types/methods/macros are AUTO-ENABLED warn-level by
# their clippy.toml config tables regardless of command-line flags — only an
# explicit allow outranks the table-driven enablement.
mapfile -t EXCLUDED < <(cargo run -q --manifest-path "$SUBMODULE/Cargo.toml" -p perf-lint -- \
    --workspace "$PWD" --config "$PWD/perf-lint.toml" \
    --print-clippy-excluded-lints strict)
FLAGS=()
i=0
while (( i < ${#RAWFLAGS[@]} - 1 )); do
    d="${RAWFLAGS[i]}"; lint="${RAWFLAGS[i + 1]}"; i=$((i + 2))
    drop=0
    for e in ${EXCLUDED[@]+"${EXCLUDED[@]}"}; do
        [[ -n "$e" && "$lint" == "$e" ]] && drop=1
    done
    if [[ $drop -eq 1 ]]; then
        FLAGS+=("-A" "$lint")
    else
        FLAGS+=("$d" "$lint")
    fi
done
if [[ ${#FLAGS[@]} -eq 0 ]]; then
    echo "error: empty strict flag list after exclusions" >&2
    exit 2
fi
echo "=== census: strict flags applied: $(( ${#FLAGS[@]} / 2 )), excluded (as -A): ${#EXCLUDED[@]}"

mapfile -t PKGS < <(cargo run -q --manifest-path "$SUBMODULE/Cargo.toml" -p perf-lint -- \
    --workspace "$PWD" --config "$PWD/perf-lint.toml" --print-clippy-packages strict)
if [[ ${#PKGS[@]} -eq 0 ]]; then
    echo "error: perf-lint.toml [clippy] strict_packages is empty" >&2
    exit 2
fi

# Note: after `| .message` the jq context is the diagnostic object itself, so
# the fields are .code.code / .spans[0] / .message — NOT .message.* (that
# re-indexes the rendered string and every warning is lost to a jq error).
RAW="${TMPDIR:-/tmp}/lint-census-raw.txt"
OUT="${TMPDIR:-/tmp}/lint-census.txt"
: > "$RAW"
for pkg in "${PKGS[@]}"; do
    echo "=== census: clippy (strict profile) $pkg"
    # unfulfilled_lint_expectations filtered: census runs -A clippy::all, so
    # #[expect]s for lints outside the strict flag list report unfulfilled —
    # census-mechanics noise, not host-code findings (the bare-clippy CI gate
    # is the context that validates those expectations).
    CLIPPY_CONF_DIR="$PWD/$SUBMODULE/config/strict" \
        cargo clippy -p "$pkg" --lib --no-deps --message-format=json -- "${FLAGS[@]}" 2>/dev/null \
        | jq -r 'select(.reason == "compiler-message")
            | .message // empty
            | select(.level == "warning")
            | select(.code.code != "unfulfilled_lint_expectations")
            | [.code.code // "adhoc", .spans[0].file_name // "?", .spans[0].line_start // 0, (.message | gsub("\n"; " "))]
            | @tsv' >> "$RAW"
done

sort "$RAW" | uniq -c | sort -rn > "$OUT"
cat "$OUT"
echo "总计(去重): $(grep -c '^' "$OUT")"
echo "---- by lint (distinct rows) ----"
sort -u "$RAW" | cut -f1 | sort | uniq -c | sort -rn
