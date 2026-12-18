//! parser-gen: compiles the declarative DOT PEG grammar (`grammars/dot.gram`)
//! into deterministic Rust literal/keyword/rule tables and a literal matcher
//! for the DOT syntax pre-scan.
//!
//! The grammar parser/IR is the vendored minimal subset of dendro-peg's
//! `dendro-peg-grammar` crate (Apache-2.0, commit 494a8bb).  Generation is a
//! pure function of the grammar text: no timestamps, paths, randomness, or
//! filesystem metadata enter the output, so `--check` can compare bytes.
//! Generated artifacts are committed; runtime code never reads `.gram` files.

use dendro_peg_grammar::{Expr as PegExpr, parse_peg_rules};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Terminal (lexical boundary) references available to the DOT grammar.
const TERMINALS: &[(&str, &str)] = &[
    ("Id", "Id"),
    ("Num", "Num"),
    ("Str", "Str"),
    ("Html", "Html"),
    ("EndOfInput", "EndOfInput"),
];

pub fn default_grammar_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("grammars/dot.gram")
}

pub fn default_out_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../graphviz/src/dot_syntax_gen.rs")
}

type TerminalName = &'static str;

fn terminal_name(name: &str) -> Result<TerminalName, String> {
    TERMINALS
        .iter()
        .find(|(rule, _)| *rule == name)
        .map(|(_, variant)| *variant)
        .ok_or_else(|| format!("unknown rule or terminal reference '{name}'"))
}

/// Map a grammar literal spelling to the DOT token class used by the runtime.
fn literal_token(text: &str) -> Result<&'static str, String> {
    let token = match text {
        "{" => "LBrace",
        "}" => "RBrace",
        "[" => "LBracket",
        "]" => "RBracket",
        "=" => "Eq",
        "," => "Comma",
        ";" => "Semi",
        ":" => "Colon",
        "+" => "Plus",
        "->" => "DirectedEdge",
        "--" => "UndirectedEdge",
        "-" => "Minus",
        _ if !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => {
            "Keyword"
        }
        other => {
            return Err(format!(
                "grammar literal {other:?} has no DOT token mapping (projection gap)"
            ));
        }
    };
    Ok(token)
}

fn collect_literals(expr: &PegExpr, out: &mut BTreeMap<String, ()>) {
    match expr {
        PegExpr::Literal(text) => {
            out.insert(text.clone(), ());
        }
        PegExpr::Reference(_) | PegExpr::Regex(_) => {}
        PegExpr::FunctionCall { arg, .. } => collect_literals(arg, out),
        PegExpr::Sequence(items) | PegExpr::Choice(items) => {
            for item in items {
                collect_literals(item, out);
            }
        }
        PegExpr::Optional(inner) | PegExpr::Repeat(inner) | PegExpr::OptionalRepeat(inner) => {
            collect_literals(inner, out)
        }
    }
}

enum Temp {
    Literal(u16),
    Terminal(&'static str),
    Rule(u16),
    Sequence(u32, u16),
    Choice(u32, u16),
    Optional(u16),
    Repeat(u16),
    OptionalRepeat(u16),
}

struct Compiler {
    literals: BTreeMap<String, u16>,
    rules: BTreeMap<String, u16>,
    exprs: Vec<Temp>,
    children: Vec<u16>,
}

impl Compiler {
    fn emit(&mut self, expr: &PegExpr) -> Result<u16, String> {
        let temp = match expr {
            PegExpr::Literal(text) => {
                let id = *self
                    .literals
                    .get(text)
                    .ok_or_else(|| format!("internal: literal {text:?} not collected"))?;
                Temp::Literal(id)
            }
            PegExpr::Reference(name) => {
                if let Ok(terminal) = terminal_name(name) {
                    Temp::Terminal(terminal)
                } else if let Some(&rule) = self.rules.get(name) {
                    Temp::Rule(rule)
                } else {
                    return Err(format!("unknown rule or terminal reference '{name}'"));
                }
            }
            PegExpr::FunctionCall { name, .. } => {
                return Err(format!(
                    "function call rule '{name}' is not supported in the DOT grammar"
                ));
            }
            PegExpr::Regex(text) => {
                return Err(format!(
                    "regex terminal {text:?} is not supported in the DOT grammar; \
                     define a named lexical terminal instead"
                ));
            }
            PegExpr::Sequence(items) => {
                let child_ids = self.emit_list(items)?;
                let start = self.children.len() as u32;
                let count = u16::try_from(child_ids.len())
                    .map_err(|_| "sequence has too many alternatives for u16".to_string())?;
                self.children.extend(child_ids);
                Temp::Sequence(start, count)
            }
            PegExpr::Choice(items) => {
                let child_ids = self.emit_list(items)?;
                let start = self.children.len() as u32;
                let count = u16::try_from(child_ids.len())
                    .map_err(|_| "choice has too many alternatives for u16".to_string())?;
                self.children.extend(child_ids);
                Temp::Choice(start, count)
            }
            PegExpr::Optional(inner) => Temp::Optional(self.emit(inner)?),
            PegExpr::Repeat(inner) => Temp::Repeat(self.emit(inner)?),
            PegExpr::OptionalRepeat(inner) => Temp::OptionalRepeat(self.emit(inner)?),
        };
        let id = u16::try_from(self.exprs.len())
            .map_err(|_| "grammar exceeds 65535 compiled expression nodes".to_string())?;
        self.exprs.push(temp);
        Ok(id)
    }

    fn emit_list(&mut self, items: &[PegExpr]) -> Result<Vec<u16>, String> {
        let mut ids = Vec::with_capacity(items.len());
        for item in items {
            ids.push(self.emit(item)?);
        }
        Ok(ids)
    }
}

/// Compile `grammar_text` (dendro-peg / DuckDB PEG rule syntax) into the
/// deterministic Rust source for `dot_syntax_gen.rs`.
pub fn generate(grammar_text: &str) -> Result<String, String> {
    let rules = parse_peg_rules(grammar_text).map_err(|e| format!("grammar parse: {e}"))?;
    if rules.is_empty() {
        return Err("grammar has no rules".to_string());
    }
    for rule in &rules {
        if !rule.parameters.is_empty() {
            return Err(format!(
                "rule '{}' is parameterized; parameterized macros are not supported \
                 by the DOT generator",
                rule.name
            ));
        }
    }

    let mut literals = BTreeMap::new();
    for rule in &rules {
        collect_literals(&rule.expr, &mut literals);
    }
    let mut literal_map = BTreeMap::new();
    for (idx, text) in literals.keys().enumerate() {
        let id = u16::try_from(idx)
            .map_err(|_| "grammar has too many distinct literals for u16".to_string())?;
        literal_token(text)?;
        literal_map.insert(text.clone(), id);
    }

    let mut rule_map = BTreeMap::new();
    for (idx, rule) in rules.iter().enumerate() {
        let id =
            u16::try_from(idx).map_err(|_| "grammar has too many rules for u16".to_string())?;
        rule_map.insert(rule.name.clone(), id);
    }
    let document_rule = *rule_map
        .get("Document")
        .ok_or_else(|| "grammar must define the root rule 'Document'".to_string())?;
    let mut compiler = Compiler {
        literals: literal_map,
        rules: rule_map,
        exprs: Vec::new(),
        children: Vec::new(),
    };
    let mut rule_roots = Vec::with_capacity(rules.len());
    for rule in &rules {
        rule_roots.push(compiler.emit(&rule.expr)?);
    }

    let mut keywords: Vec<&str> = Vec::new();
    for text in literals.keys() {
        if literal_token(text)? == "Keyword" {
            keywords.push(text);
        }
    }

    let mut out = String::new();
    out.push_str("// @generated by parser-gen from tools/parser-gen/grammars/dot.gram.\n");
    out.push_str("// Do not edit by hand; regenerate with:\n");
    out.push_str("//   cargo run -q -p parser-gen -- --grammar tools/parser-gen/grammars/dot.gram --out graphviz/src/dot_syntax_gen.rs\n");
    out.push_str(
        "// The declarative grammar is parsed only at generation time; runtime consumes\n",
    );
    out.push_str("// these committed tables and never reads .gram files.\n\n");

    out.push_str("pub(crate) static KEYWORDS: &[&str] = &[\n");
    for keyword in &keywords {
        let _ = writeln!(out, "    {keyword:?},");
    }
    out.push_str("];\n\n");

    out.push_str("pub(crate) static LITERALS: &[&str] = &[\n");
    for text in literals.keys() {
        let _ = writeln!(out, "    {text:?},");
    }
    out.push_str("];\n\n");

    out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n");
    out.push_str("pub(crate) enum Terminal {\n");
    for (_, variant) in TERMINALS {
        let _ = writeln!(out, "    {variant},");
    }
    out.push_str("}\n\n");

    out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n");
    out.push_str("#[allow(dead_code, reason = \"complete generated PEG expression vocabulary; the grammar may use a subset\")]\n");
    out.push_str("pub(crate) enum Expr {\n");
    out.push_str("    Literal(u16),\n");
    out.push_str("    Terminal(Terminal),\n");
    out.push_str("    Rule(u16),\n");
    out.push_str("    Sequence(u32, u16),\n");
    out.push_str("    Choice(u32, u16),\n");
    out.push_str("    Optional(u16),\n");
    out.push_str("    Repeat(u16),\n");
    out.push_str("    OptionalRepeat(u16),\n");
    out.push_str("}\n\n");

    out.push_str("pub(crate) struct RuleSpec {\n");
    out.push_str("    pub name: &'static str,\n");
    out.push_str("    pub root: u16,\n");
    out.push_str("}\n\n");

    out.push_str("pub(crate) static EXPRS: &[Expr] = &[\n");
    for expr in &compiler.exprs {
        let line = match expr {
            Temp::Literal(id) => format!("Literal({id})"),
            Temp::Terminal(name) => format!("Terminal(Terminal::{name})"),
            Temp::Rule(id) => format!("Rule({id})"),
            Temp::Sequence(start, count) => format!("Sequence({start}, {count})"),
            Temp::Choice(start, count) => format!("Choice({start}, {count})"),
            Temp::Optional(child) => format!("Optional({child})"),
            Temp::Repeat(child) => format!("Repeat({child})"),
            Temp::OptionalRepeat(child) => format!("OptionalRepeat({child})"),
        };
        let _ = writeln!(out, "    Expr::{line},");
    }
    out.push_str("];\n\n");

    out.push_str("pub(crate) static CHILDREN: &[u16] = &[\n");
    for chunk in compiler.children.chunks(16) {
        out.push_str("    ");
        for (i, child) in chunk.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{child}");
        }
        out.push_str(",\n");
    }
    out.push_str("];\n\n");

    out.push_str("pub(crate) static RULES: &[RuleSpec] = &[\n");
    for (rule, root) in rules.iter().zip(rule_roots.iter()) {
        let _ = writeln!(
            out,
            "    RuleSpec {{ name: {:?}, root: {} }},",
            rule.name, root
        );
    }
    out.push_str("];\n\n");

    let _ = writeln!(
        out,
        "pub(crate) const DOCUMENT_RULE: u16 = {document_rule};\n"
    );

    out.push_str("pub(crate) fn match_literal(\n");
    out.push_str("    id: u16,\n");
    out.push_str("    kind: crate::dot_syntax::DotTokenKind,\n");
    out.push_str("    text: &str,\n");
    out.push_str(") -> bool {\n");
    out.push_str("    use crate::dot_syntax::DotTokenKind;\n");
    out.push_str("    match id {\n");
    for (idx, text) in literals.keys().enumerate() {
        let token = literal_token(text)?;
        if token == "Keyword" {
            let _ = writeln!(
                out,
                "        {idx} => kind == DotTokenKind::Id && text.eq_ignore_ascii_case(LITERALS[{idx}]), // {text:?}"
            );
        } else {
            let _ = writeln!(
                out,
                "        {idx} => kind == DotTokenKind::{token}, // {text:?}"
            );
        }
    }
    out.push_str("        _ => false,\n");
    out.push_str("    }\n");
    out.push_str("}\n");
    Ok(out)
}

/// Generate from a grammar file on disk.
pub fn generate_file(grammar_path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(grammar_path)
        .map_err(|e| format!("cannot read {}: {e}", grammar_path.display()))?;
    generate(&text)
}

/// Check the committed artifact is byte-identical to fresh generation.
pub fn check(grammar_path: &Path, out_path: &Path) -> Result<(), String> {
    let generated = generate_file(grammar_path)?;
    let committed = std::fs::read_to_string(out_path)
        .map_err(|e| format!("cannot read {}: {e}", out_path.display()))?;
    if committed != generated {
        return Err(format!(
            "{} is stale; run: cargo run -q -p parser-gen -- --grammar {} --out {}",
            out_path.display(),
            grammar_path.display(),
            out_path.display()
        ));
    }
    Ok(())
}
