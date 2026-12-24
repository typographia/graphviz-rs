//! Structural + TableGen-schema verifier for Drawing IR.

use crate::model::{Attr, Module, Operation, Type, ValueId};
use crate::schema_gen::{
    self, AttrTypeInfo, KeyInfo, KeyKind, OpInfo, PortInfo, Shape, StorageColumnInfo, StorageKind,
};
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

/// Verify a module at a trust boundary: parse output, decoded artifact, or
/// external input.  Hot internal paths use [`debug_assert_valid`] instead so
/// release builds do not pay repeated full validation.
pub fn verify_at_boundary(module: &Module) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    // Every SSA id must be unique across the whole module …
    let mut defined: DenseMap<&Type> = DenseMap::default();
    // … but a use is only legal when the definition precedes it in the same
    // block or in an enclosing region (no use-before-def, no sibling/parent
    // escape of region-scoped values).
    let mut scope: Scope<'_> = Scope::default();
    let mut introduced: Vec<ValueId> = Vec::new();
    let mut identities: Vec<(&str, &str)> = Vec::new();
    verify_block(
        &module.ops,
        &mut scope,
        &mut defined,
        &mut introduced,
        &mut identities,
        &mut errors,
    );
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Backwards-compatible name for [`verify_at_boundary`].
pub fn verify_module(module: &Module) -> Result<(), Vec<VerifyError>> {
    verify_at_boundary(module)
}

/// Debug-only invariant check for already-validated modules.  No-op in
/// release builds; panics with the verifier diagnostics in debug builds.
#[inline]
pub fn debug_assert_valid(module: &Module) {
    #[cfg(debug_assertions)]
    if let Err(errors) = verify_at_boundary(module) {
        panic!("drawing-ir: module failed verification: {errors:?}");
    }
    #[cfg(not(debug_assertions))]
    let _ = module;
}

/// Values visible in a block: their type and, when the defining op has an
/// `id` attr, that id (used to cross-check id references against operands).
/// Borrowed from the module so verification clones no types or ids.
pub(crate) type Scope<'a> = DenseMap<(&'a Type, Option<&'a str>)>;

/// Sparse-or-dense map keyed by SSA value id.  Frontend modules number values
/// densely, so an indexed `Vec` avoids one BTreeMap allocation per value; ids
/// beyond the dense cap fall back to a small sparse map.
const DENSE_ID_LIMIT: usize = 1 << 20;
pub struct DenseMap<T> {
    dense: Vec<Option<T>>,
    sparse: BTreeMap<ValueId, T>,
}

impl<T> Default for DenseMap<T> {
    fn default() -> Self {
        DenseMap {
            dense: Vec::new(),
            sparse: BTreeMap::new(),
        }
    }
}

impl<T: Copy> DenseMap<T> {
    pub(crate) fn get(&self, id: &ValueId) -> Option<&T> {
        let index = *id as usize;
        if index < DENSE_ID_LIMIT {
            return self.dense.get(index).and_then(|slot| slot.as_ref());
        }
        self.sparse.get(id)
    }

    pub(crate) fn insert(&mut self, id: ValueId, value: T) -> Option<T> {
        let index = id as usize;
        if index < DENSE_ID_LIMIT {
            if self.dense.len() <= index {
                self.dense.resize(index + 1, None);
            }
            return self.dense[index].replace(value);
        }
        self.sparse.insert(id, value)
    }

    pub(crate) fn remove(&mut self, id: &ValueId) -> Option<T> {
        let index = *id as usize;
        if index < DENSE_ID_LIMIT {
            return self.dense.get_mut(index).and_then(|slot| slot.take());
        }
        self.sparse.remove(id)
    }
}

fn verify_block<'a>(
    ops: &'a [Operation],
    scope: &mut Scope<'a>,
    defined: &mut DenseMap<&'a Type>,
    introduced: &mut Vec<ValueId>,
    identities: &mut Vec<(&'a str, &'a str)>,
    errors: &mut Vec<VerifyError>,
) {
    let introduced_mark = introduced.len();
    let identity_mark = identities.len();
    for op in ops {
        let own_id = match op.attrs.get("id") {
            Some(Attr::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        if let Some(id) = own_id {
            identities.push((op.name.as_str(), id));
        }
        if let Some((info, verifier)) = schema_gen::op_schema(&op.name) {
            verifier(op, scope, errors);
            verify_op_hooks(op, info, scope, errors);
        } else {
            errors.push(VerifyError {
                op: op.name.clone(),
                message: "unknown op (not in TableGen schema)".to_string(),
            });
        }
        // Results become visible only after the op itself has been checked:
        // an op cannot consume its own results.
        for (id, ty) in &op.results {
            if defined.insert(*id, ty).is_some() {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: format!("duplicate SSA value %{id}"),
                });
            }
            scope.insert(*id, (ty, own_id));
            introduced.push(*id);
        }
        for region in &op.regions {
            verify_block(&region.ops, scope, defined, introduced, identities, errors);
        }
    }
    for id in introduced.drain(introduced_mark..) {
        scope.remove(&id);
    }
    identities[identity_mark..].sort_unstable();
    for pair in identities[identity_mark..].windows(2) {
        if pair[0] == pair[1] {
            errors.push(VerifyError {
                op: pair[0].0.to_string(),
                message: format!("duplicate identity id '{}' in the same scope", pair[0].1),
            });
        }
    }
    identities.truncate(identity_mark);
}

pub(crate) fn verify_op_with_schema<'a>(
    op: &Operation,
    scope: &Scope<'a>,
    info: &'static OpInfo,
    errors: &mut Vec<VerifyError>,
) {
    let start = errors.len();
    verify_op_into(op, scope, info, errors);
    for error in &mut errors[start..] {
        if error.op.is_empty() {
            error.op = op.name.clone();
        }
    }
}

fn verify_op_into<'a>(
    op: &Operation,
    scope: &Scope<'a>,
    info: &'static OpInfo,
    errors: &mut Vec<VerifyError>,
) {
    // operand ids + types
    if op.operands.len() != op.operand_types.len() {
        errors.push(err("operand/types length mismatch"));
    }
    for (i, &id) in op.operands.iter().enumerate() {
        match scope.get(&id) {
            None => errors.push(err(&format!(
                "operand %{id} is not defined (definitions must precede uses and live in this or an enclosing region)"
            ))),
            Some((actual, _)) => {
                if let Some(ty) = op.operand_types.get(i)
                    && ty != *actual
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
    check_ports(
        info.operands,
        op.operand_types.iter(),
        op.operand_types.len(),
        "operand",
        errors,
    );
    check_ports(
        info.results,
        op.results.iter().map(|(_, ty)| ty),
        op.results.len(),
        "result",
        errors,
    );
    // Attributes: required present, no unknown unless discardable.  The
    // generated per-op lookup is a closed match; scalar kinds use typed checks
    // without any schema search.
    for required in info.required_attrs {
        if !op.attrs.contains_key(*required) {
            errors.push(err(&format!("missing required attribute '{required}'")));
        }
    }
    let lookup = info.attr_lookup;
    for (key, value) in &op.attrs {
        let column = lookup(key);
        if column.is_none() && !key.starts_with("discardable.") {
            errors.push(err(&format!("unknown attribute '{key}'")));
        }
        if let Some(column) = column {
            check_storage_value(key, value, column, errors);
        }
    }
    check_algorithm_options(op, info, errors);
    check_layout_metadata_blobs(op, info, errors);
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
}

fn check_storage_value(
    key: &str,
    value: &Attr,
    column: &StorageColumnInfo,
    errors: &mut Vec<VerifyError>,
) {
    let ok = match column.storage {
        StorageKind::I64 => matches!(value, Attr::Int(_)),
        StorageKind::F64 => matches!(value, Attr::Float(_)),
        StorageKind::Bool => matches!(value, Attr::Bool(_)),
        StorageKind::Str => matches!(value, Attr::Str(_)),
        StorageKind::Bytes => matches!(value, Attr::Bytes(_)),
        StorageKind::Unit => matches!(value, Attr::Unit),
        StorageKind::Type => matches!(value, Attr::Type(_)),
        _ => {
            check_typed_attr(key, value, column.kind, column.attr_type, errors);
            return;
        }
    };
    if !ok {
        errors.push(err(&format!(
            "attribute '{key}' expects {}, got {value:?}",
            column.kind
        )));
        return;
    }
    if let Attr::Float(v) = value
        && !v.is_finite()
    {
        errors.push(err(&format!("attribute '{key}' has non-finite float")));
    }
}

fn check_layout_metadata_blobs(op: &Operation, info: &OpInfo, errors: &mut Vec<VerifyError>) {
    if info.dialect != "layout" {
        return;
    }
    let Some(Attr::Dict(meta)) = op.attrs.get("metadata") else {
        return;
    };
    for key in meta.keys() {
        if is_engine_private_blob(key) {
            errors.push(err(&format!(
                "layout op metadata must not carry engine-private blob '{key}'"
            )));
        }
    }
}

fn is_engine_private_blob(key: &str) -> bool {
    matches!(key, "graphviz_layout_state" | "graphviz_attrs_state")
        || key.contains("blob")
        || (key.ends_with("_state") && (key.starts_with("graphviz_") || key.starts_with("engine_")))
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
fn check_ports<'a>(
    specs: &[PortInfo],
    actual_types: impl Iterator<Item = &'a Type>,
    actual_count: usize,
    what: &str,
    errors: &mut Vec<VerifyError>,
) {
    let unbounded = specs.iter().any(|p| p.variadic);
    let min = specs.iter().filter(|p| !p.optional && !p.variadic).count();
    let max = if unbounded { usize::MAX } else { specs.len() };
    if actual_count < min || actual_count > max {
        errors.push(err(&format!(
            "{what} count {actual_count} outside schema range {min}..={}",
            if max == usize::MAX {
                "inf".to_string()
            } else {
                max.to_string()
            }
        )));
        return;
    }
    for (i, ty) in actual_types.enumerate() {
        if unbounded {
            // Variadic ports have no fixed index; the element is legal when
            // any declared port accepts it.  This stays allocation-free on
            // the happy path (the union is only formatted for diagnostics).
            let allowed_any = specs.iter().any(|p| {
                p.types.contains(&"any") || p.types.contains(&"*") || p.types.contains(&ty.name())
            });
            if allowed_any {
                continue;
            }
            let mut union: Vec<&'static str> = Vec::new();
            for p in specs {
                for t in p.types {
                    if !union.contains(t) {
                        union.push(t);
                    }
                }
            }
            if union.is_empty() {
                continue;
            }
            errors.push(err(&format!(
                "{what} type !{} not allowed at #{i} (variadic allows: {})",
                ty.name(),
                union.join(", ")
            )));
            continue;
        }
        let Some(port) = specs.get(i) else {
            continue;
        };
        let allowed = port.types;
        if allowed.is_empty() || allowed.contains(&"any") || allowed.contains(&"*") {
            continue;
        }
        if !allowed.contains(&ty.name()) {
            errors.push(err(&format!(
                "{what} type !{} not allowed at #{i} (port '{}' allows: {})",
                ty.name(),
                port.name,
                allowed.join(", ")
            )));
        }
    }
}

fn check_typed_attr(
    key: &str,
    value: &Attr,
    kind: &str,
    attr_type: Option<&'static AttrTypeInfo>,
    errors: &mut Vec<VerifyError>,
) {
    if let Some(t) = attr_type {
        match t.shape {
            Shape::Enum => verify_enum_info(key, value, t, errors),
            Shape::Struct => check_struct(key, value, t, errors),
            Shape::Opaque => check_attr_primitive(key, value, kind, errors),
        }
        return;
    }
    check_attr_primitive(key, value, kind, errors)
}

#[inline]
fn value_is_finite(value: &Attr) -> bool {
    !contains_non_finite(value)
}

fn report_non_finite_path(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    report_non_finite(key, value, errors);
}

fn check_struct(key: &str, value: &Attr, t: &AttrTypeInfo, errors: &mut Vec<VerifyError>) {
    let Attr::Dict(map) = value else {
        let declared = t.keys.iter().map(|k| k.name).collect::<Vec<_>>().join(", ");
        errors.push(err(&format!(
            "attribute '{key}' expects a dictionary with keys of {} ({declared}), got {value:?}",
            t.name
        )));
        return;
    };
    check_struct_map(key, key, map, t, errors);
}

/// Primitive kind check shared by opaque attrs and undeclared kinds.
fn check_attr_primitive(key: &str, value: &Attr, kind: &str, errors: &mut Vec<VerifyError>) {
    let ok = match kind {
        "str" => matches!(value, Attr::Str(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "unit" => matches!(value, Attr::Unit),
        "type" => matches!(value, Attr::Type(_)),
        k if k.starts_with("list<") => matches!(value, Attr::Array(_)),
        // structured attrs without a declared key schema are dictionaries
        // (or string/opaque payload)
        _ => matches!(
            value,
            Attr::Dict(_) | Attr::Str(_) | Attr::Array(_) | Attr::Bytes(_)
        ),
    };
    if !ok {
        errors.push(err(&format!(
            "attribute '{key}' expects {}, got {value:?}",
            kind
        )));
    }
    match kind {
        "f64" => {
            if let Attr::Float(v) = value
                && !v.is_finite()
            {
                errors.push(err(&format!("attribute '{key}' has non-finite float")));
            }
        }
        "str" | "bytes" | "bool" | "i64" | "unit" | "type" => {}
        _ => check_finite(key, value, errors),
    }
}

fn verify_enum_info(
    attr_key: &str,
    value: &Attr,
    t: &'static AttrTypeInfo,
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Str(s) if t.open || t.values.contains(&s.as_str()) => {}
        Attr::Str(s) => errors.push(err(&format!(
            "attribute '{attr_key}' value '{s}' is not a declared {} (declared: {})",
            t.name,
            t.values.join(", ")
        ))),
        other => errors.push(err(&format!(
            "attribute '{attr_key}' expects {} (string enum), got {other:?}",
            t.name
        ))),
    }
}

fn check_key_enum(
    attr_key: &str,
    key: &str,
    value: &Attr,
    t: &'static AttrTypeInfo,
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Str(s) if t.open || t.values.contains(&s.as_str()) => {}
        Attr::Str(s) => errors.push(err(&format!(
            "attribute '{attr_key}' key '{key}' value '{s}' is not a declared {} (declared: {})",
            t.name,
            t.values.join(", ")
        ))),
        other => errors.push(err(&format!(
            "attribute '{attr_key}' key '{key}' expects {} (string enum), got {other:?}",
            t.name
        ))),
    }
}

const KEY_STR: u8 = 0;
const KEY_BYTES: u8 = 1;
const KEY_BOOL: u8 = 2;
const KEY_I64: u8 = 3;
const KEY_F64: u8 = 4;
const KEY_LIST: u8 = 5;
const KEY_DICT: u8 = 6;
const KEY_ANY: u8 = 7;

fn check_key_kind(
    attr_key: &str,
    key: &str,
    value: &Attr,
    kind: u8,
    errors: &mut Vec<VerifyError>,
) {
    match kind {
        KEY_STR => {
            if !matches!(value, Attr::Str(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects str, got {value:?}"
                )));
            }
        }
        KEY_BYTES => {
            if !matches!(value, Attr::Bytes(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects bytes, got {value:?}"
                )));
            }
        }
        KEY_BOOL => {
            if !matches!(value, Attr::Bool(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects bool, got {value:?}"
                )));
            }
        }
        KEY_I64 => {
            if !matches!(value, Attr::Int(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects i64, got {value:?}"
                )));
            }
        }
        KEY_F64 => match value {
            Attr::Float(number) => {
                if !number.is_finite() {
                    errors.push(err(&format!("attribute '{key}' has non-finite float")));
                }
            }
            other => errors.push(err(&format!(
                "attribute '{attr_key}' key '{key}' expects f64, got {other:?}"
            ))),
        },
        KEY_LIST => {
            if !matches!(value, Attr::Array(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects list, got {value:?}"
                )));
            } else if !value_is_finite(value) {
                report_non_finite_path(&format!("{attr_key}.{key}"), value, errors);
            }
        }
        KEY_DICT => {
            if !matches!(value, Attr::Dict(_)) {
                errors.push(err(&format!(
                    "attribute '{attr_key}' key '{key}' expects dict, got {value:?}"
                )));
            } else if !value_is_finite(value) {
                report_non_finite_path(&format!("{attr_key}.{key}"), value, errors);
            }
        }
        KEY_ANY if !value_is_finite(value) => {
            report_non_finite_path(&format!("{attr_key}.{key}"), value, errors);
        }
        _ => {}
    }
}

fn check_key_list_inner(
    attr_key: &str,
    key: &str,
    value: &Attr,
    inner: &str,
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                check_list_element(attr_key, key, index, item, inner, errors);
            }
        }
        other => errors.push(err(&format!(
            "attribute '{attr_key}' key '{key}' expects list<{inner}>, got {other:?}"
        ))),
    }
}

fn check_struct_map(
    attr: &str,
    key: &str,
    map: &BTreeMap<String, Attr>,
    t: &AttrTypeInfo,
    errors: &mut Vec<VerifyError>,
) {
    let lookup = t.key_lookup;
    for (k, v) in map {
        match lookup(k) {
            Some(ki) => check_key_value(key, k, v, ki, errors),
            None if t.open => {
                if contains_non_finite(v) {
                    check_finite(&format!("{attr}.{key}.{k}"), v, errors);
                }
            }
            None => errors.push(err(&format!(
                "attribute '{key}' has undeclared key '{k}' (declared keys of {}: {})",
                t.name,
                t.keys
                    .iter()
                    .map(|ki| ki.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }
    for required in t.required_keys {
        if !map.contains_key(*required) {
            errors.push(err(&format!(
                "attribute '{key}' is missing required key '{required}' of {}",
                t.name
            )));
        }
    }
}

fn check_list_element(
    attr: &str,
    key: &str,
    index: usize,
    value: &Attr,
    inner: &str,
    errors: &mut Vec<VerifyError>,
) {
    if let Some(t) = schema_gen::attr_type(inner) {
        match t.shape {
            Shape::Enum => {
                if let Attr::Str(s) = value {
                    if !t.open && !t.values.contains(&s.as_str()) {
                        errors.push(err(&format!(
                            "attribute '{attr}' key '{key}' element {index} value '{s}' is not a declared {} (declared: {})",
                            t.name,
                            t.values.join(", ")
                        )));
                    }
                } else {
                    errors.push(err(&format!(
                        "attribute '{attr}' key '{key}' element {index} expects {} (string enum), got {value:?}",
                        t.name
                    )));
                }
            }
            Shape::Struct => match value {
                Attr::Dict(map) => check_struct_map(key, key, map, t, errors),
                other => errors.push(err(&format!(
                    "attribute '{attr}' key '{key}' element {index} expects a dictionary with keys of {} ({}), got {other:?}",
                    t.name,
                    t.keys.iter().map(|k| k.name).collect::<Vec<_>>().join(", ")
                ))),
            },
            Shape::Opaque => check_finite(key, value, errors),
        }
        return;
    }
    if !check_primitive_kind(inner, value) {
        errors.push(err(&format!(
            "attribute '{attr}' key '{key}' element {index} expects {inner}, got {value:?}"
        )));
    }
    match inner {
        "str" | "bytes" | "bool" | "i64" | "unit" | "type" => {}
        "f64" => {
            if let Attr::Float(v) = value
                && !v.is_finite()
            {
                errors.push(err(&format!("attribute '{key}' has non-finite float")));
            }
        }
        _ => check_finite(key, value, errors),
    }
}

fn check_primitive_kind(kind: &str, value: &Attr) -> bool {
    match kind {
        "str" => matches!(value, Attr::Str(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "unit" => matches!(value, Attr::Unit),
        "type" => matches!(value, Attr::Type(_)),
        "list" | "dict" | "any" => true,
        k if k.starts_with("list<") => matches!(value, Attr::Array(_)),
        _ => matches!(
            value,
            Attr::Dict(_) | Attr::Str(_) | Attr::Array(_) | Attr::Bytes(_)
        ),
    }
}

fn check_key_value(
    attr: &str,
    key: &str,
    value: &Attr,
    ki: &KeyInfo,
    errors: &mut Vec<VerifyError>,
) {
    match ki.kind_code {
        KeyKind::Str => check_key_kind(attr, key, value, KEY_STR, errors),
        KeyKind::Bytes => check_key_kind(attr, key, value, KEY_BYTES, errors),
        KeyKind::Bool => check_key_kind(attr, key, value, KEY_BOOL, errors),
        KeyKind::I64 => check_key_kind(attr, key, value, KEY_I64, errors),
        KeyKind::F64 => check_key_kind(attr, key, value, KEY_F64, errors),
        KeyKind::List => check_key_kind(attr, key, value, KEY_LIST, errors),
        KeyKind::Dict => check_key_kind(attr, key, value, KEY_DICT, errors),
        KeyKind::Any => check_key_kind(attr, key, value, KEY_ANY, errors),
        KeyKind::ListInner => {
            let inner = ki
                .kind
                .strip_prefix("list<")
                .and_then(|s| s.strip_suffix('>'))
                .unwrap_or("");
            check_key_list_inner(attr, key, value, inner, errors);
        }
        KeyKind::EnumAttr => {
            let enum_type = schema_gen::ATTRS
                .get(usize::from(ki.enum_index))
                .expect("generated enum key index");
            check_key_enum(attr, key, value, enum_type, errors);
        }
        KeyKind::Other => {}
    }
}

/// Ops that name a layout algorithm (`engine`, an AlgorithmRefAttr) and
/// carry an `options` dict validate the options against that algorithm's
/// declared option table: declared options are type-checked, undeclared
/// options are rejected unless the algorithm is open (`open = 1`).
/// The engine value itself and the dict shape are already checked by the
/// enum/struct attr checks; nothing is reported twice here.
fn check_algorithm_options(op: &Operation, info: &OpInfo, errors: &mut Vec<VerifyError>) {
    if !info.has_algorithm_options {
        return;
    }
    let (Some(Attr::Str(engine)), Some(Attr::Dict(map))) =
        (op.attrs.get("engine"), op.attrs.get("options"))
    else {
        return;
    };
    let Some(alg) = schema_gen::algorithm(engine) else {
        return;
    };
    for (k, v) in map {
        match alg.options.iter().find(|o| o.name == k.as_str()) {
            Some(o) => {
                if let Some(t) = schema_gen::attr_type(o.kind)
                    && t.shape == Shape::Enum
                {
                    match v {
                        Attr::Str(s) if t.open || t.values.contains(&s.as_str()) => {}
                        Attr::Str(s) => errors.push(err(&format!(
                            "algorithm '{}' option '{k}' value '{s}' is not a declared {} (declared: {})",
                            alg.name,
                            t.name,
                            t.values.join(", ")
                        ))),
                        _ => errors.push(err(&format!(
                            "algorithm '{}' option '{k}' expects {} (string enum; declared: {}), got {v:?}",
                            alg.name,
                            t.name,
                            t.values.join(", ")
                        ))),
                    }
                } else if !option_kind_ok(o.kind, v) {
                    errors.push(err(&format!(
                        "algorithm '{}' option '{k}' expects {}, got {v:?}",
                        alg.name, o.kind
                    )));
                }
            }
            None if alg.open => {}
            None => {
                let declared = alg
                    .options
                    .iter()
                    .map(|o| o.name)
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(err(&format!(
                    "algorithm '{}' has no option '{k}' (declared: {declared})",
                    alg.name
                )));
            }
        }
    }
}

fn option_kind_ok(kind: &str, value: &Attr) -> bool {
    match kind {
        "str" => matches!(value, Attr::Str(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "list" => matches!(value, Attr::Array(_)),
        "dict" => matches!(value, Attr::Dict(_)),
        _ => true,
    }
}

/// Op-level verifiers run for ops declared with `hasVerifier = 1`.
///
/// Generic rule for every such op: an id reference never points at the op
/// itself (a node cannot be its own parent, a slide cannot sit on itself).
fn verify_op_hooks(
    op: &Operation,
    info: &OpInfo,
    _scope: &Scope<'_>,
    errors: &mut Vec<VerifyError>,
) {
    if !info.has_verifier {
        return;
    }
    if let Some(Attr::Str(own)) = op.attrs.get("id") {
        for (k, v) in &op.attrs {
            if k.ends_with("_id") && k != "id" && matches!(v, Attr::Str(s) if s == own) {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: format!("attribute '{k}' references the op's own id '{own}'"),
                });
            }
        }
    }
}

/// Non-finite floats are rejected everywhere, including inside nested
/// arrays and dictionaries (a NaN inside a bbox is still not serializable
/// canonically).
fn check_finite(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    // Happy path: no key formatting.  Only a value that actually contains a
    // non-finite float walks again to produce the precise path and message.
    if !contains_non_finite(value) {
        return;
    }
    report_non_finite(key, value, errors);
}

fn contains_non_finite(value: &Attr) -> bool {
    match value {
        Attr::Float(v) => !v.is_finite(),
        Attr::Array(items) => {
            for item in items {
                match item {
                    Attr::Float(v) => {
                        if !v.is_finite() {
                            return true;
                        }
                    }
                    Attr::Array(inner) => {
                        for sub in inner {
                            match sub {
                                Attr::Float(v) => {
                                    if !v.is_finite() {
                                        return true;
                                    }
                                }
                                other => {
                                    if contains_non_finite(other) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    Attr::Dict(map) => {
                        for value in map.values() {
                            match value {
                                Attr::Float(v) => {
                                    if !v.is_finite() {
                                        return true;
                                    }
                                }
                                other => {
                                    if contains_non_finite(other) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    other => {
                        if contains_non_finite(other) {
                            return true;
                        }
                    }
                }
            }
            false
        }
        Attr::Dict(map) => {
            for value in map.values() {
                match value {
                    Attr::Float(v) => {
                        if !v.is_finite() {
                            return true;
                        }
                    }
                    Attr::Array(items) => {
                        for item in items {
                            match item {
                                Attr::Float(v) => {
                                    if !v.is_finite() {
                                        return true;
                                    }
                                }
                                other => {
                                    if contains_non_finite(other) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    other => {
                        if contains_non_finite(other) {
                            return true;
                        }
                    }
                }
            }
            false
        }
        _ => false,
    }
}

fn report_non_finite(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    match value {
        Attr::Float(v) if !v.is_finite() => {
            errors.push(err(&format!("attribute '{key}' has non-finite float")));
        }
        Attr::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                report_non_finite(&format!("{key}[{i}]"), item, errors);
            }
        }
        Attr::Dict(map) => {
            for (k, v) in map {
                report_non_finite(&format!("{key}.{k}"), v, errors);
            }
        }
        _ => {}
    }
}
