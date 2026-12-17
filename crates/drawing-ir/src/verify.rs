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
    let mut values: BTreeMap<ValueId, Type> = BTreeMap::new();
    collect_values(&module.ops, &mut values, &mut errors);
    verify_ops(&module.ops, &values, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn collect_values(
    ops: &[Operation],
    values: &mut BTreeMap<ValueId, Type>,
    errors: &mut Vec<VerifyError>,
) {
    for op in ops {
        for (id, ty) in &op.results {
            if values.insert(*id, ty.clone()).is_some() {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: format!("duplicate SSA value %{id}"),
                });
            }
        }
        for region in &op.regions {
            collect_values(&region.ops, values, errors);
        }
    }
}

fn verify_ops(ops: &[Operation], values: &BTreeMap<ValueId, Type>, errors: &mut Vec<VerifyError>) {
    for op in ops {
        if let Err(mut errs) = verify_op(op, values) {
            for e in &mut errs {
                if e.op.is_empty() {
                    e.op = op.name.clone();
                }
            }
            errors.append(&mut errs);
        }
        for region in &op.regions {
            verify_ops(&region.ops, values, errors);
        }
    }
}

fn verify_op(op: &Operation, values: &BTreeMap<ValueId, Type>) -> Result<(), Vec<VerifyError>> {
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
        match values.get(&id) {
            None => errors.push(err(&format!("operand %{id} is not defined"))),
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

fn check_ports(
    specs: &[PortInfo],
    actual_types: &[Type],
    what: &str,
    errors: &mut Vec<VerifyError>,
) {
    let mut min = 0usize;
    let mut unbounded = false;
    let mut allowed: Vec<&'static str> = Vec::new();
    for p in specs {
        if p.variadic {
            unbounded = true;
        } else if !p.optional {
            min += 1;
        }
        for t in p.types {
            if !allowed.contains(t) {
                allowed.push(t);
            }
        }
    }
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
    }
    for ty in actual_types {
        if allowed.is_empty() || allowed.contains(&"any") || allowed.contains(&"*") {
            continue;
        }
        if !allowed.contains(&ty.name()) {
            errors.push(err(&format!(
                "{what} type !{} not allowed (allowed: {})",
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
        "bool" => matches!(value, Attr::Bool(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "unit" => matches!(value, Attr::Unit),
        "type" => matches!(value, Attr::Type(_)),
        k if k.starts_with("list<") => matches!(value, Attr::Array(_)),
        // structured attrs are dictionaries (or string token/opaque payload)
        _ => matches!(value, Attr::Dict(_) | Attr::Str(_) | Attr::Array(_)),
    };
    if !ok {
        errors.push(err(&format!(
            "attribute '{key}' expects {}, got {value:?}",
            spec.kind
        )));
    }
    if let Attr::Float(v) = value
        && !v.is_finite()
    {
        errors.push(err(&format!("attribute '{key}' has non-finite float")));
    }
}
