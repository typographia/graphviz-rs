# AGENTS.md

## Shift Left: prevent classes of errors

When a mistake is corrected or discovered:

1. Fix the symptom **and** identify the root cause (type, schema, ownership, lifecycle, missing invariant).
2. Prefer eliminating the error class structurally: stronger types/closed schemas, a shared helper/generator, or a single lowering path. Avoid duplicating the same logic per dialect.
3. Then add the cheapest durable check: unit/integration test, generated-schema `--check`, conformance, or static lint.
4. Only record a rule here or in a skill when it is durable and not over-engineered.

Do not leave the same class of bug reachable through another dialect/call site after a local fix.

## Dialect architecture

- Frontends are **parsers/adapters**. Shared semantic capabilities (sequence, class members, ER fields, notes, categories, annotations, screens, tables, charts) belong in shared lowering / canonical attrs, not in dialect-specific `body` keys.
- Never add dialect-private keys to `PayloadAttr`/`body` for new work. Use typed attrs while a dialect adapter is still needed; converge on shared feature ops/accessors where semantics align.
- `semantics.rs` views are the canonical read path for cross-dialect concepts. Keep raw spelling only where semantics genuinely differ.
- Parse conformance is a hard invariant: `python3 tools/conformance/run.py --no-pixel` must stay 100% for every dialect.

## Required checks after IR changes

```bash
cargo run -q -p drawing-ir-tblgen -- --check
cargo test -q -p drawing-ir
cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-paperdraw,text-penrose,text-textusm
cargo clippy -q -p drawing-ir -p graphviz-rs --all-features --all-targets -- -D warnings
bash judge/gates/{ir-schema,feature-matrix,conformance-ratchet}.sh
bash judge/gates/perf-baseline.sh --skip-perf-lint --skip-type-size
```

Keep `tools/rust-perf-lint` out of commits (`git commit -- ':!tools/rust-perf-lint'`).
