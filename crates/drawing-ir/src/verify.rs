//! Structural + TableGen-schema verifier for Drawing IR.

use crate::model::{Attr, Module, Operation, Type, ValueId};
use crate::schema_gen::{self, AttrInfo, PortInfo};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError {
    pub op: String,
    pub message: String,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.op, self.message)
    }
}
impl std::error::Error for VerifyError {}

pub fn verify_module(module: &Module) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    // Every SSA id must be unique across the whole module …
    let mut defined: BTreeMap<ValueId, Type> = BTreeMap::new();
    // … but a use is only legal when the definition precedes it in the same
    // block or in an enclosing region (no use-before-def, no sibling/parent
    // escape of region-scoped values).
    let mut scope: BTreeMap<ValueId, Type> = BTreeMap::new();
    verify_block(&module.ops, &mut scope, &mut defined, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn verify_block(
    ops: &[Operation],
    scope: &mut BTreeMap<ValueId, Type>,
    defined: &mut BTreeMap<ValueId, Type>,
    errors: &mut Vec<VerifyError>,
) {
    for op in ops {
        if let Err(mut errs) = verify_op(op, scope) {
            for e in &mut errs {
                if e.op.is_empty() {
                    e.op = op.name.clone();
                }
            }
            errors.append(&mut errs);
        }
        // Results become visible only after the op itself has been checked:
        // an op cannot consume its own results.
        for (id, ty) in &op.results {
            if defined.insert(*id, ty.clone()).is_some() {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: format!("duplicate SSA value %{id}"),
                });
            }
            scope.insert(*id, ty.clone());
        }
        for region in &op.regions {
            // Nested regions see enclosing definitions; definitions made
            // inside a region do not leak out.
            let mut inner = scope.clone();
            verify_block(&region.ops, &mut inner, defined, errors);
        }
    }
}

fn verify_op(op: &Operation, scope: &BTreeMap<ValueId, Type>) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    let Some(info) = schema_gen::lookup(&op.name) else {
        return Err(vec![VerifyError {
            op: op.name.clone(),
            message: "unknown op (not in TableGen schema)".to_string(),
        }]);
    };
    // operand ids + types
    if op.operands.len() != op.operand_types.len() {
        errors.push(err("operand/types length mismatch"));
    }
    for (i, &id) in op.operands.iter().enumerate() {
        match scope.get(&id) {
            None => errors.push(err(&format!(
                "operand %{id} is not defined (definitions must precede uses and live in this or an enclosing region)"
            ))),
            Some(actual) => {
                if let Some(ty) = op.operand_types.get(i)
                    && ty != actual
                {
                    errors.push(err(&format!(
                        "operand %{id} type {} does not match definition {}",
                        ty.name(),
                        actual.name()
                    )));
                }
            }
        }
    }
    check_ports(info.operands, &op.operand_types, "operand", &mut errors);
    let result_types: Vec<Type> = op.results.iter().map(|(_, t)| t.clone()).collect();
    check_ports(info.results, &result_types, "result", &mut errors);
    // attributes: required present, no unknown unless discardable.
    for spec in info.attrs {
        if !spec.optional && !op.attrs.contains_key(spec.name) {
            errors.push(err(&format!("missing required attribute '{}'", spec.name)));
        }
    }
    for (key, value) in &op.attrs {
        if !info.attrs.iter().any(|a| a.name == key.as_str()) && !key.starts_with("discardable.") {
            errors.push(err(&format!("unknown attribute '{key}'")));
        }
        if let Some(spec) = info.attrs.iter().find(|a| a.name == key.as_str()) {
            check_attr_value(key, value, spec, &mut errors);
        }
    }
    // regions: only counts required here (single-block regions); region ops
    // are checked by the caller walk.
    let min_regions = info
        .regions
        .iter()
        .filter(|r| !r.kind.contains("Optional"))
        .count();
    if op.regions.len() < min_regions {
        errors.push(err(&format!(
            "expected at least {min_regions} region(s), got {}",
            op.regions.len()
        )));
    }
    if !info.regions.iter().any(|r| r.kind.contains("Variadic"))
        && op.regions.len() > info.regions.len()
    {
        errors.push(err(&format!(
            "expected at most {} region(s), got {}",
            info.regions.len(),
            op.regions.len()
        )));
    }
    if op.successors.len() > info.successors.len() {
        errors.push(err("too many successors"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn err(message: &str) -> VerifyError {
    VerifyError {
        op: String::new(),
        message: message.to_string(),
    }
}

/// Port checks are positional: the i-th actual type must satisfy the i-th
/// schema port, not merely belong to the union of all ports (which would let
/// e.g. a parent-typed operand pass where a primitive is required).
fn check_ports(
    specs: &[PortInfo],
    actual_types: &[Type],
    what: &str,
    errors: &mut Vec<VerifyError>,
) {
    let unbounded = specs.iter().any(|p| p.variadic);
    let min = specs.iter().filter(|p| !p.optional && !p.variadic).count();
    let max = if unbounded { usize::MAX } else { specs.len() };
    if actual_types.len() < min || actual_types.len() > max {
        errors.push(err(&format!(
            "{what} count {} outside schema range {min}..={}",
            actual_types.len(),
            if max == usize::MAX {
                "inf".to_string()
            } else {
                max.to_string()
            }
        )));
        return;
    }
    // Variadic ports have no fixed index; fall back to the union for them.
    let union: Vec<&'static str> = if unbounded {
        let mut u: Vec<&'static str> = Vec::new();
        for p in specs {
            for t in p.types {
                if !u.contains(t) {
                    u.push(t);
                }
            }
        }
        u
    } else {
        Vec::new()
    };
    for (i, ty) in actual_types.iter().enumerate() {
        let (allowed, port) = match specs.get(i) {
            Some(p) if !unbounded => (p.types, p.name),
            _ => (union.as_slice(), "variadic"),
        };
        if allowed.is_empty() || allowed.contains(&"any") || allowed.contains(&"*") {
            continue;
        }
        if !allowed.contains(&ty.name()) {
            errors.push(err(&format!(
                "{what} type !{} not allowed at #{i} (port '{port}' allows: {})",
                ty.name(),
                allowed.join(", ")
            )));
        }
    }
}

fn check_attr_value(key: &str, value: &Attr, spec: &AttrInfo, errors: &mut Vec<VerifyError>) {
    let kind = spec.kind;
    let ok = match kind {
        "str" => matches!(value, Attr::Str(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "unit" => matches!(value, Attr::Unit),
        "type" => matches!(value, Attr::Type(_)),
        k if k.starts_with("list<") => matches!(value, Attr::Array(_)),
        // structured attrs are dictionaries (or string/opaque payload)
        _ => matches!(
            value,
            Attr::Dict(_) | Attr::Str(_) | Attr::Array(_) | Attr::Bytes(_)
        ),
    };
    if !ok {
        errors.push(err(&format!(
            "attribute '{key}' expects {}, got {value:?}",
            spec.kind
        )));
    }
    check_finite(key, value, errors);
}

/// Non-finite floats are rejected everywhere, including inside nested
/// arrays and dictionaries (a NaN inside a bbox is still not serializable
/// canonically).
fn check_finite(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    match value {
        Attr::Float(v) if !v.is_finite() => {
            errors.push(err(&format!("attribute '{key}' has non-finite float")));
        }
        Attr::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                check_finite(&format!("{key}[{i}]"), item, errors);
            }
        }
        Attr::Dict(map) => {
            for (k, v) in map {
                check_finite(&format!("{key}.{k}"), v, errors);
            }
        }
        _ => {}
    }
}
