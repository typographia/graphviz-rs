# Parser Generation (G-T2I-13): LLVM/dendro-peg analysis, DOT pilot, adoption plan

Status: DOT pilot and Mermaid header external-frontend pilot implemented and gated;
opportunity matrix and integration decision recorded. The declarative grammars are
compile-time input only. The generated Rust tables are committed
(`graphviz/src/dot_syntax_gen.rs`, `graphviz/src/mermaid_syntax_gen.rs`), the runtime never
reads `.gram` files, and no runtime dependency was added.

## 1. Reference architecture mapping (LLVM/MLIR TableGen vs dendro-peg)

| Concern | LLVM/MLIR reference | dendro-peg (commit `494a8bb`, Apache-2.0) | This repo's DOT pilot |
|---|---|---|---|
| Declarative source | `.td` records/classes | `.gram` PEG rules + `.overlay` directives + keyword lists | `tools/parser-gen/grammars/dot.gram` |
| IR / records | TableGen records, `LLVM` dialect/op definitions | `crates/grammar`: `Grammar`, `Rule`, `Expr` PEG IR (`parse_peg_rules`) | Vendored minimal `dendro-peg-grammar` (`grammar.rs` verbatim + trimmed `lib.rs`) under `tools/parser-gen/vendor/dendro-peg-grammar` |
| Parsing / validation | TableGen parser/record checker | Grammar loader, duplicate/undefined/unused checks, keyword maps, overlays, macro expansion | Generator validates root `Document`, literal token mapping, unknown references, parameterized macros, regex terminals, duplicates (via portered parser) |
| Backend | TableGen backends emit C++/Rust/inc | `crates/codegen`: `Backend` trait, Rust/C++ backends, `--check` byte reproduction | `tools/parser-gen`: pure function `generate(&str) -> String`, CLI `--check` / `--stdout`, deterministic artifact |
| Runtime | Generated parser tables + runtime support | `crates/runtime`: pure-std, `#![forbid(unsafe_code)]`, DuckDB-specific tokenizer/matchers/packrat tree/byte offsets | `graphviz/src/dot_syntax.rs`: generic PEG interpreter + generated keyword/literal/expr/rule tables over cgraph lexer tokens, parse tree with token spans |
| Semantic authority | Hand-written passes after generated parser | Semantic checks (`checks.rs`) and `crates/parser` example | Hand-written cgraph parser remains Graphviz byte-parity/semantic authority; `DotFrontend` runs generated pre-scan + cgraph fallback |
| Determinism | Fixed record iteration/order | Sorted literal/keyword tables, fixed profile order, `regen --check` | `BTreeMap`/sorted tables, no timestamps/paths in output, gate runs `parser-gen --check` |
| Schema/IR | `llvm-tblgen` for ops/verifier | Grammar-derived keyword/literal tables | Existing `drawing-ir-tblgen` (`crates/drawing-ir/src/schema_gen.rs`) remains the IR/schema generator; unchanged by this pilot |

Key distinction: dendro-peg's `runtime`/`codegen` encode DuckDB SQL semantics (SQL tokenizer,
identifier suggestion masks, semantic checks, 7.6k lines). They are not generic DOT runtime
components. The reusable, zero-dependency part is the PEG grammar IR/parser (`crates/grammar`,
~1.6k lines with no external dependencies), so the pilot vendors only that subset and supplies
a small generic PEG interpreter for DOT tokens. The vendored source is unmodified for
`grammar.rs`; see `tools/parser-gen/vendor/dendro-peg-grammar/PROVENANCE.md` and `NOTICE`.

## 2. Parser-generation opportunity matrix

Evidence is from this checkout (base `71ee503` plus this branch). At this base only the DOT
frontend is implemented (`graphviz/src/ir_frontend.rs:79`); Mermaid/PlantUML/D2/Penrose/
PaperDraw/TextUSM are the reference scope recorded in `docs/TEXT2IR.md` §1/§4/§7 and modeled
in the Drawing IR schema (`crates/drawing-ir/src/schema_gen.rs`). The matrix separates what
can be generated from a declarative grammar (syntax/lexical skeleton and parse tree/spans)
from what must remain hand-written (semantic actions, compatibility/byte parity, lowering,
numeric/layout solving).

| Frontend | Declaratively generatable (grammar/tables/parser) | Must remain hand-written (semantic/compat boundary) | Evidence in repo / reference |
|---|---|---|---|
| **DOT / Graphviz** | Graph header `strict?` + `graph`/`digraph`, IDs/quoted strings/numbers/HTML token classes, keyword/literal tables, punctuation and `->`/`--`, `{...}` bodies, `graph`/`node`/`edge` attr statements, attr lists `[a=b, ...]`, node ports, subgraphs, edge chains, quoted `+` concatenation, parse tree + spans (implemented pilot) | cgraph lexer byte/error spelling (BOM projection, badly delimited numbers, comments/strings/HTML scanning), cgraph parser semantic scopes (subgraph frames, node/edge identity, defaults/inheritance, attribute binding, record/HTML byte semantics), Graphviz 16.1.3 error messages and layout/render parity, IR projection + `verify_module` | Implemented: `tools/parser-gen/grammars/dot.gram`, `graphviz/src/dot_syntax_gen.rs`, `graphviz/src/dot_syntax.rs`; authority: `graphviz/src/cgraph/lexer.rs`, `graphviz/src/cgraph/parser.rs`, `graphviz/src/ir_frontend.rs` |
| **Mermaid** | Diagram kind/header and keyword tables, flowchart/sequence/class/state/ER core statement and block structure, indentation/brace rules, generic node/edge/attribute syntax, IDs/strings/edge-label tokens, parse tree/spans for front-end diagnostics | Template strings / markdown labels / CSS-class and `init` directives, expression/theme semantics, diagram-specific lowering to `diagram.*` (sequence/ER payload conventions), unsupported syntax diagnostics, layout attribute backfill | `docs/TEXT2IR.md` §1/§4/§7; IR `diagram.document.kind` enum includes `mermaid` (`schema_gen.rs:775`); reference frontends in `~/src.diagram-port` (mermaid-rs-renderer/pele/ondine) |
| **PlantUML** | `@startuml`/`@enduml` shell, keyword/block tables (`start`/`stop`, `if/else/endif`, partitions), member/attribute/method line syntax, arrow/relationship modifier tokens, common diagram syntax across core kinds, parse tree/spans | Preprocessor/macros/includes and scripting, complex 29-diagram-type semantics, styling/theme/skinparam semantics, PlantUML compatibility error text, lowering/layout for non-graph dialects | `docs/TEXT2IR.md` §1/§4/§7; `diagram.document.kind` includes `plantuml` (`schema_gen.rs:775`); reference `~/src.diagram-port` plantuml-rs/plantuml-little |
| **D2** | Object/container/connection/label/description block syntax, declarations, keyword/literal/punctuation tables, indentation or brace structure per D2 grammar, attributes, sequence/table block skeletons, strings/escapes, parse tree/spans | Semantic inheritance/override resolution, layout attributes and container lowering, connection resolution/ports, D2 profile layout semantics, `d2-ports`/TALA/ELK/dagre mapping, exact D2 diagnostics | Layout profile/engine already present: `graphviz/src/layout/profile.rs` (`Profile::D2`), `graphviz/src/layout/neato/ports.rs`/`D2PORTS_ATTRS`; `docs/TEXT2IR.md` §7; reference `~/src.diagram-port/d2-rs`, d2-little |
| **Penrose** | Domain/Substance/Style declaration syntax, type/value/predicate tokens, `forall`/`where` clause shape, block/brace structure, string/identifier/number tables, parse tree/spans (three separate grammars) | Type checking, selector matching, optimization/energy solving, styling/composition semantics, TeX/MathJax label handling, conversion of solved shapes to DrawIR | IR dialect `penrose.*` in `crates/drawing-ir/defs/penrose.td` / `schema_gen.rs:860-867`; `docs/TEXT2IR.md` §1/§4/§7; reference `~/src.svg/penrose` @ `d46d92b7b` |
| **PaperDraw** | Structured plan/figure/table/artist record format (JSON/YAML or fixed plan schema): schema-driven decoding and validation against `paperdraw.*` attrs, deterministic parse errors with source positions where input is structured | Free-text/agent instructions, figure planning/aesthetic preferences, proofread/fact-check workflow, LaTeX install/reference processing, drawing layout decisions | `crates/drawing-ir/defs/paperdraw.td`; `schema_gen.rs:848-857`; `docs/TEXT2IR.md` §1/§4/§7; reference `~/src.svg/PaperDraw` @ `5de7daa` (Python harness, not a PEG language) |
| **TextUSM** | Indentation hierarchy, list/item markers, diagram-type headers, table/sequence block line grammar, token tables and indentation stack spans | Diagram semantic mapping to shared IR, table/sequence geometry, editor/reference parity, conversion conventions to Mermaid/Markdown | `docs/TEXT2IR.md` §1/§4/§7 records it as syntax/reference only (Elm/TS/Go, not a Rust frontend); reference `~/src.diagram-port/textusm` |

DOT pilot's exact generated surface (§7 in `docs/TEXT2IR.md`):

- `tools/parser-gen/grammars/dot.gram` (declarative PEG; compiled only at generation/check time).
- `graphviz/src/dot_syntax_gen.rs` (committed): sorted `KEYWORDS`, sorted `LITERALS`, generated
  `match_literal` token-class mapping, flattened `EXPRS`/`CHILDREN` grammar IR, `RULES`,
  `DOCUMENT_RULE`.
- `graphviz/src/dot_syntax.rs` (hand-written, generic): token/span bridge over the existing
  `cgraph::lexer::Lexer`, generic PEG interpreter with packrat memoization, parse tree rule
  spans and deterministic lexical/syntax errors with 1-based line/column.
- Integration: `DotFrontend::parse` runs the generated pre-scan before cgraph; cgraph remains
  authoritative and accepts valid DOT outside the pre-scan subset (compatibility fallback).
  When cgraph rejects, the generated diagnostic supplies the span; default DOT/SVG output is
  untouched.

## 3. Integration decision for dendro-peg

Decision: **vendor a minimal, self-contained grammar-IR subset and generate DOT tables/code
with a build-time tool; do not depend on an external absolute path or the DuckDB-specific
runtime**.

- Location: `tools/parser-gen/` is a workspace member (`tools/parser-gen/Cargo.toml`).
- Vendored crate: `tools/parser-gen/vendor/dendro-peg-grammar/` contains the unmodified
  `src/grammar.rs` from dendro-peg `crates/grammar` @ `494a8bb`, a trimmed `src/lib.rs`
  exposing only the generic PEG IR/parser, `LICENSE` (Apache-2.0), `NOTICE` (including the
  upstream DuckDB MIT provenance of the portered parser) and `PROVENANCE.md`.
- Why not the whole dendro-peg workspace: `loader.rs`/`keyword.rs`/`overlay.rs` are DuckDB
  SQL layout/keyword-specific; `crates/runtime` is 7.6k lines of DuckDB tokenizer/matcher/
  semantic checks and would violate the no-new-runtime-deps / wasm-size / DOT-byte-parity
  constraints. Its generic ideas (packrat memoization, parse tree, byte offset) are mirrored
  in a small DOT-specific runtime.
- Offline/self-contained: workspace path dependency only
  (`dendro-peg-grammar = { path = "vendor/dendro-peg-grammar" }`), zero third-party crates in
  `parser-gen`, no Cargo.toml absolute paths, no build-script/network access, normal builds
  never invoke the generator.
- Determinism and `--check`: generator output is produced from `BTreeMap`/rule order/grammar
  order with no timestamps, absolute paths, randomness or filesystem iteration. Gate runs
  `cargo run -q -p parser-gen -- --grammar tools/parser-gen/grammars/dot.gram --out graphviz/src/dot_syntax_gen.rs --check`
  (byte comparison).
- Runtime isolation: generated `graphviz/src/dot_syntax_gen.rs` is committed; runtime code
  has no `.gram`/file access and no external dependencies. `graphviz/Cargo.toml` dependencies
  are unchanged.
- License/provenance: vendored files keep Apache-2.0 `LICENSE` + `NOTICE`, with exact source
  repo/commit/file mapping in `PROVENANCE.md`.
- Future extraction if multiple frontends need the full engine: promote a generic PEG
  matcher/runtime crate into `tools/parser-gen` (or extract dendro-peg's `Backend` trait and
  packrat engine without DuckDB tokenizers) and keep the same vendored grammar subset; do not
  add dendro-peg as a default runtime dependency.

## 4. Phased adoption plan and guarantees

### Phases

1. **P0 (done in this branch): DOT syntax pilot + gate.** Declarative grammar, vendored
   grammar subset, deterministic generator, committed artifact, pre-scan wired into
   `DotFrontend` with cgraph compatibility fallback, tests for `--check`, legal/invalid
   tokens/syntax/spans, registry parsing, and `judge/gates/parser-generation.sh`.
2. **P1: broaden DOT and remove duplicate keyword tables.** Extend `dot.gram` to cover the
   full cgraph-consistent DOT surface (all HTML/record/port/concatenation and assignment
   shapes), run differential tests against cgraph on the DOT corpus, then let generated
   tables replace hard-coded keyword/literal tables in the cgraph parser/lexer boundary
   where byte parity allows. Keep semantic actions/default binding/HTML/record/error spelling
   hand-written in cgraph.
3. **P2 (done in this branch): Mermaid header external pilot.** Added
   `tools/parser-gen/grammars/mermaid.gram`, a Mermaid profile in `parser-gen` (terminal
   vocabulary, literal mapping, runtime type path, output path inferred from the grammar
   stem), and the committed `graphviz/src/mermaid_syntax_gen.rs`. The hand-written
   `classify_header` keyword table in `frontends::mermaid` is replaced by the generated
   PEG parser; only rule-to-kind lowering and the rest of the diagram semantics stay
   hand-written (see §5).
4. **P3: shared grammar-IR/codegen backend.** Factor the generator backend over the
   vendored dendro-peg grammar IR (rule/overlay/profile model), add per-grammar `--check`
   targets to the gate, and keep `drawing-ir-tblgen` as the single schema/verifier generator.

### Guarantees

- **Determinism:** grammar text is the only input; sorted literal/keyword tables and rule
  order define output order; identical bytes across runs and `--check`.
- **No runtime grammar reads:** runtime consumes committed tables only; no filesystem/network
  access in generated/runtime code.
- **No new default dependencies:** generator tool is workspace-only; `graphviz` dependencies,
  default features and wasm feature split unchanged; optional/opt-in features untouched.
- **No unsafe:** vendored grammar subset contains no `unsafe` (and declares
  `#![forbid(unsafe_code)]`); DOT runtime/generator use safe Rust only.
- **Error spans:** lexical and syntax errors are value results with 1-based line/column and
  byte offset where available; `DotFrontend` propagates them as `FrontendError.span`.
- **Compatibility/parity:** cgraph parser and renderer remain authoritative; generated
  pre-scan failures never reject input cgraph accepts; default DOT/SVG outputs and Graphviz
  16.1.3 baseline tests unchanged; `drawing-ir` schema hash unchanged.
- **Verifier fail-closed:** existing `verify_module` / TableGen schema gate remains mandatory;
  parser generation does not bypass IR validation.

## 5. External-frontend pilot: Mermaid header grammar

The second grammar package uses the same dendro-peg grammar IR subset and deterministic
generator but targets an external frontend (Mermaid, opt-in `text-mermaid`).

- **Declarative grammar:** `tools/parser-gen/grammars/mermaid.gram` declares the header
  skeleton `Document <- Header Tail? EndOfInput`, 23 header-kind rules keyed by 23 canonical
  Mermaid kinds (31 case-insensitive keyword aliases: `flowchart`/`graph`,
  `classDiagram`/`class`, `stateDiagram`/`state`, `C4Context`…`c4`, beta suffixes such as
  `sankey-beta`, etc.), plus the `TailText` and `EndOfInput` terminals.
- **Multi-grammar generator:** `tools/parser-gen` selects a profile from the grammar file stem
  (`dot.gram` -> `Profile::Dot`, `mermaid.gram` -> `Profile::Mermaid`) and emits
  `graphviz/src/<profile>_syntax_gen.rs`. `--out` defaults from the profile; the existing DOT
  invocation and `graphviz/src/dot_syntax_gen.rs` remain byte-identical. The Mermaid artifact
  has sorted `KEYWORDS`/`LITERALS` (31 each), `Terminal`, the compact PEG `Expr`/`CHILDREN`/
  `RULES`/`DOCUMENT_RULE` tables, and `match_literal` matching a `MermaidTokenKind::Word`
  case-insensitively. Its module declaration uses `#[rustfmt::skip]`.
- **Integration point:** `graphviz/src/mermaid_syntax.rs` (feature-gated with
  `text-mermaid`) tokenizes the trimmed header line into a leading ASCII-alphanumeric
  `Word`, a trimmed `Tail` remainder and `Eof`, then runs the generic packrat PEG interpreter
  over the generated tables. `frontends/mermaid.rs::classify_header` calls
  `mermaid_syntax::parse_header`; the parse tree's matched keyword rule name is lowered to
  `MermaidKind` by the small hand-written `kind_from_header_rule` match, and the trimmed
  `rest` is returned unchanged. The former hand-written header keyword `TABLE` is gone.
  Header boundary semantics are preserved: `flowchartX` is rejected while
  `flowchart TD`, `sankey-beta`, `C4Container` and leading-punctuation inputs behave as
  before.
- **What remains hand-written:** the rule-to-`MermaidKind` lowering, per-kind body parsers
  (flowchart/class/state/sequence/ER/chart/extra kinds), directive/comment/frontmatter
  handling, semantic IR encoding, and compatibility error strings/spans in
  `frontends/mermaid.rs`. Only the header lexical/syntax skeleton is generated.
- **Error spans and determinism:** `MermaidHeaderError` reports message, byte offset, 1-based
  column, token index and sorted expected literals/terminals; the frontend still returns
  `FrontendError` with the header line/column span and the existing
  `unrecognized Mermaid diagram header` message for unsupported/mutated headers. Generated
  tables and parse results are deterministic across runs.
- **Regenerate/check and tests:**
  - `cargo run -q -p parser-gen -- --grammar tools/parser-gen/grammars/mermaid.gram --out graphviz/src/mermaid_syntax_gen.rs --check`
  - `cargo test -q -p graphviz-rs --features text-mermaid --test parser_generation`
  - `cargo test -q -p graphviz-rs --features text-mermaid --test mermaid_frontend`
  - `bash judge/gates/parser-generation.sh` (checks both DOT and Mermaid artifacts, generator,
    parser-generation and frontend tests)
- **Limitations:** the Mermaid grammar intentionally covers only header classification (no
  body statement/edge/sequence grammar yet); unsupported header rules remain an explicit
  error, and default builds/graphviz DOT output are unaffected because the Mermaid modules are
  compiled only with `text-mermaid`.

