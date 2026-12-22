//! Cross-dialect shared semantic views over Drawing IR.
//!
//! Different text2ir frontends (DOT, Mermaid, PlantUML, D2, TextUSM, ...) keep
//! dialect-specific spelling in `body`/`metadata` for round-trip fidelity, but
//! several concepts are semantically the *same* across dialects.  This module
//! provides canonical, lossless-preserving views for the semantically
//! consistent subset so layout/render/tooling layers can consume shared
//! semantics without forcing dialects into one syntactic shape:
//!
//! - class/object members (`member` attr conventions: Mermaid wrapper dict,
//!   PlantUML array, D2 `d2_class_members` body);
//! - ER/SQL entity fields (`entity` attr fields/attributes, D2 `d2_columns`,
//!   TextUSM ER columns);
//! - sequence participants/messages/fragments (`sequence` attr + dialect
//!   body markers);
//! - relation/UML-multiplicity and ER cardinality views (all key spellings,
//!   with raw notation preserved);
//! - chart data (Mermaid/PlantUML `categories`/`series`/`slices`/`data`);
//! - table data (`diagram.table` columns/rows/header/caption/notes);
//! - label markup format (`dot_label_kind` / `d2_label_kind`).
//!
//! Only constructs with the same meaning are normalized.  Dialect-specific
//! meanings are preserved in `raw`/`dialect` fields or left in the operation
//! body/metadata; see `docs/DIALECT-IR-ALIGNMENT.md` for the alignment matrix
//! and non-shared boundaries.

use crate::model::{Attr, Module, Operation};
use crate::schema_gen::{OpInterfaceId, OpKind, has_interface, op_kind};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// Attribute helpers
// ---------------------------------------------------------------------------

fn as_dict(attr: &Attr) -> Option<&BTreeMap<String, Attr>> {
    match attr {
        Attr::Dict(map) => Some(map),
        _ => None,
    }
}

fn dict_at<'a>(attrs: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    attrs.get(key).and_then(as_dict)
}

fn str_at<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn int_at(map: &BTreeMap<String, Attr>, key: &str) -> Option<i64> {
    match map.get(key) {
        Some(Attr::Int(value)) => Some(*value),
        _ => None,
    }
}

fn float_at(map: &BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match map.get(key) {
        Some(Attr::Float(value)) => Some(*value),
        _ => None,
    }
}

fn bool_at(map: &BTreeMap<String, Attr>, key: &str) -> Option<bool> {
    match map.get(key) {
        Some(Attr::Bool(value)) => Some(*value),
        _ => None,
    }
}

fn strings_from(attr: &Attr) -> Vec<String> {
    match attr {
        Attr::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Attr::Str(value) => Some(value.clone()),
                _ => None,
            })
            .collect(),
        Attr::Str(value) => vec![value.clone()],
        _ => Vec::new(),
    }
}

fn string_list(map: &BTreeMap<String, Attr>, key: &str) -> Vec<String> {
    map.get(key).map(strings_from).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Class members
// ---------------------------------------------------------------------------

/// Canonical class/object member kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClassMemberKind {
    Field,
    Method,
    Separator,
    Stereotype,
    Other(String),
}

/// Canonical class/object member view.
///
/// `kind` normalizes Mermaid's `member` (unparenthesized field) and PlantUML's
/// `field` to [`ClassMemberKind::Field`], `return`/`return_type` to
/// `return_type`, and keeps D2 `d2_class_members` (columns with constraints) as
/// fields with `constraints` preserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassMember {
    pub kind: ClassMemberKind,
    pub raw: Option<String>,
    pub name: Option<String>,
    pub visibility: Option<String>,
    pub is_static: bool,
    pub is_abstract: bool,
    pub ty: Option<String>,
    pub params: Option<String>,
    pub return_type: Option<String>,
    pub value: Option<String>,
    pub stereotype: Option<String>,
    pub constraints: Vec<String>,
}

impl ClassMember {
    pub fn kind_name(&self) -> &str {
        match &self.kind {
            ClassMemberKind::Field => "field",
            ClassMemberKind::Method => "method",
            ClassMemberKind::Separator => "separator",
            ClassMemberKind::Stereotype => "stereotype",
            ClassMemberKind::Other(name) => name.as_str(),
        }
    }
}

fn parse_class_member_kind(raw: &str, default: ClassMemberKind) -> ClassMemberKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "field" | "member" | "attribute" | "property" => ClassMemberKind::Field,
        "method" | "operation" | "function" => ClassMemberKind::Method,
        "separator" => ClassMemberKind::Separator,
        "stereotype" => ClassMemberKind::Stereotype,
        "" => default,
        other => ClassMemberKind::Other(other.to_string()),
    }
}

fn class_member_from_map(
    map: &BTreeMap<String, Attr>,
    default_kind: ClassMemberKind,
) -> ClassMember {
    let kind = map
        .get("kind")
        .and_then(|attr| match attr {
            Attr::Str(value) => Some(value.as_str()),
            _ => None,
        })
        .map(|raw| parse_class_member_kind(raw, default_kind.clone()))
        .unwrap_or(default_kind);
    ClassMember {
        kind,
        raw: str_at(map, "raw").map(str::to_string),
        name: str_at(map, "name").map(str::to_string),
        visibility: str_at(map, "visibility").map(|v| v.to_ascii_lowercase()),
        is_static: bool_at(map, "static").unwrap_or(false),
        is_abstract: bool_at(map, "abstract").unwrap_or(false),
        ty: str_at(map, "type").map(str::to_string),
        params: str_at(map, "params").map(str::to_string),
        return_type: str_at(map, "return_type")
            .or_else(|| str_at(map, "return"))
            .map(str::to_string),
        value: str_at(map, "value").map(str::to_string),
        stereotype: str_at(map, "stereotype").map(str::to_string),
        constraints: string_list(map, "constraints"),
    }
}

fn push_member_value(attr: &Attr, out: &mut Vec<ClassMember>) {
    match attr {
        Attr::Dict(map) => {
            if let Some(Attr::Array(items)) = map.get("members") {
                for item in items {
                    if let Some(member) = as_dict(item) {
                        out.push(class_member_from_map(member, ClassMemberKind::Field));
                    }
                }
            } else if map.contains_key("kind")
                || map.contains_key("name")
                || map.contains_key("raw")
            {
                out.push(class_member_from_map(map, ClassMemberKind::Field));
            }
        }
        Attr::Array(items) => {
            for item in items {
                match item {
                    Attr::Dict(map) => {
                        out.push(class_member_from_map(map, ClassMemberKind::Field));
                    }
                    Attr::Str(raw) => {
                        out.push(ClassMember {
                            kind: ClassMemberKind::Field,
                            raw: Some(raw.clone()),
                            name: Some(raw.clone()),
                            visibility: None,
                            is_static: false,
                            is_abstract: false,
                            ty: None,
                            params: None,
                            return_type: None,
                            value: None,
                            stereotype: None,
                            constraints: Vec::new(),
                        });
                    }
                    _ => {}
                }
            }
        }
        Attr::Str(raw) => out.push(ClassMember {
            kind: ClassMemberKind::Field,
            raw: Some(raw.clone()),
            name: Some(raw.clone()),
            visibility: None,
            is_static: false,
            is_abstract: false,
            ty: None,
            params: None,
            return_type: None,
            value: None,
            stereotype: None,
            constraints: Vec::new(),
        }),
        _ => {}
    }
}

/// Extract canonical class/object members from a `diagram.node` operation.
///
/// Supported conventions:
/// - `member` attr as canonical array / PlantUML array;
/// - `member` attr as Mermaid wrapper dict `{kind: "class-members", members: [...]}`;
/// - D2 body `d2_class_members` array of `{name, type, constraints}`;
/// - fallback body `fields` array (Mermaid duplicate).
///
/// Fields absent from the dialect (e.g. D2 class fields have no visibility)
/// stay `None`/empty rather than being fabricated.
pub fn class_members(node: &Operation) -> Vec<ClassMember> {
    let mut out = Vec::new();
    if let Some(member) = node.attrs.get("member") {
        push_member_value(member, &mut out);
    }
    let body = dict_at(&node.attrs, "body");
    let d2_node = dict_at(&node.attrs, "d2_node");
    let members = d2_node
        .and_then(|map| map.get("class_members"))
        .or_else(|| body.and_then(|map| map.get("d2_class_members")));
    if out.is_empty()
        && let Some(Attr::Array(items)) = members
    {
        for item in items {
            if let Some(map) = as_dict(item) {
                out.push(class_member_from_map(map, ClassMemberKind::Field));
            }
        }
    }
    if out.is_empty()
        && let Some(body) = body
        && let Some(Attr::Array(items)) = body.get("fields")
    {
        for item in items {
            if let Some(map) = as_dict(item) {
                out.push(class_member_from_map(map, ClassMemberKind::Field));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Entity / table fields
// ---------------------------------------------------------------------------

/// Canonical ER/SQL field (column/attribute) view.
///
/// Names, types, key/constraint tokens, comments/labels/stereotypes/raw text
/// are shared across Mermaid ER, PlantUML ER/IE, D2 SQL tables and TextUSM ER.
/// Key tokens are normalized (`PK`/`primary_key` -> `primary_key`, `FK` ->
/// `foreign_key`, `UK`/`unique` -> `unique`); ambiguous notations such as
/// PlantUML crowfoot `*` stay the neutral token `key` with `raw` preserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityField {
    pub name: String,
    pub ty: Option<String>,
    pub keys: Vec<String>,
    pub comment: Option<String>,
    pub label: Option<String>,
    pub stereotype: Option<String>,
    pub raw: Option<String>,
}

fn normalize_key_token(raw: &str) -> String {
    let normalized = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    match normalized.as_str() {
        "pk" | "primary" | "primary_key" | "primary_key_constraint" => "primary_key".to_string(),
        "fk" | "foreign_key" | "foreign_key_constraint" => "foreign_key".to_string(),
        "uk" | "unq" | "unique" | "unique_key" | "unique_constraint" => "unique".to_string(),
        "nn" | "not_null" | "not_null_constraint" => "not_null".to_string(),
        "key" => "key".to_string(),
        _ => normalized,
    }
}

fn push_keys(raw_keys: &[String], out: &mut Vec<String>) {
    for key in raw_keys {
        let normalized = normalize_key_token(key);
        if !normalized.is_empty() && !out.contains(&normalized) {
            out.push(normalized);
        }
    }
}

fn entity_field_from_map(map: &BTreeMap<String, Attr>) -> Option<EntityField> {
    let raw = str_at(map, "raw").map(str::to_string);
    let name = str_at(map, "name")
        .map(str::to_string)
        .or_else(|| raw.clone())?;
    let ty = str_at(map, "type")
        .or_else(|| str_at(map, "data_type"))
        .map(str::to_string);
    let mut keys = Vec::new();
    push_keys(&string_list(map, "keys"), &mut keys);
    push_keys(&string_list(map, "qualifiers"), &mut keys);
    push_keys(&string_list(map, "constraints"), &mut keys);
    if bool_at(map, "key") == Some(true) {
        push_keys(&["key".to_string()], &mut keys);
    }
    if bool_at(map, "primary_key") == Some(true) {
        push_keys(&["primary_key".to_string()], &mut keys);
    }
    Some(EntityField {
        name,
        ty,
        keys,
        comment: str_at(map, "comment").map(str::to_string),
        label: str_at(map, "label").map(str::to_string),
        stereotype: str_at(map, "stereotype").map(str::to_string),
        raw,
    })
}

fn push_fields_from_array(attr: &Attr, out: &mut Vec<EntityField>) {
    if let Attr::Array(items) = attr {
        for item in items {
            match item {
                Attr::Dict(map) => {
                    if let Some(field) = entity_field_from_map(map) {
                        out.push(field);
                    }
                }
                Attr::Str(raw) => out.push(EntityField {
                    name: raw.clone(),
                    ty: None,
                    keys: Vec::new(),
                    comment: None,
                    label: None,
                    stereotype: None,
                    raw: Some(raw.clone()),
                }),
                _ => {}
            }
        }
    }
}

/// Extract canonical entity/table fields from a node operation.
///
/// Reads Mermaid/PlantUML `entity.attributes` / `entity.fields`, D2 SQL-table
/// `body.d2_columns`, and TextUSM ER-table `body.columns`.
pub fn entity_fields(node: &Operation) -> Vec<EntityField> {
    let mut out = Vec::new();
    if let Some(entity) = node.attrs.get("entity").and_then(as_dict) {
        if let Some(attr) = entity.get("attributes") {
            push_fields_from_array(attr, &mut out);
        }
        if out.is_empty()
            && let Some(attr) = entity.get("fields")
        {
            push_fields_from_array(attr, &mut out);
        }
    }
    let body = dict_at(&node.attrs, "body");
    let d2_node = dict_at(&node.attrs, "d2_node");
    let d2_columns = d2_node
        .and_then(|map| map.get("columns"))
        .or_else(|| body.and_then(|map| map.get("d2_columns")));
    if out.is_empty()
        && let Some(attr) = d2_columns
    {
        push_fields_from_array(attr, &mut out);
    }
    if out.is_empty()
        && let Some(body) = body
        && let Some(attr) = body.get("columns")
    {
        push_fields_from_array(attr, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------
// Sequence semantics
// ---------------------------------------------------------------------------

/// Canonical sequence message kind (derived from raw kind + reply flag).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SequenceMessageKind {
    Sync,
    Async,
    Reply,
    Destroy,
    Found,
    Lost,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceParticipant {
    pub id: String,
    pub label: String,
    /// Canonical participant kind (actor / participant / boundary / control /
    /// entity / database / collections / queue; unknown values preserved).
    pub kind: Option<String>,
    /// Activation event actions (PlantUML/Mermaid `activation`/`activations`).
    pub activation_events: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceMessage {
    pub id: String,
    pub source_id: Option<String>,
    pub target_id: Option<String>,
    pub label: Option<String>,
    pub kind: SequenceMessageKind,
    pub kind_raw: Option<String>,
    pub arrow: Option<String>,
    pub reply: bool,
    pub number: Option<i64>,
    pub activation: Option<String>,
    pub destroy: bool,
    pub fragment_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceFragment {
    pub id: String,
    pub label: Option<String>,
    pub kind: String,
    pub guards: Vec<String>,
    pub operands: i64,
    pub parent_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SequenceModel {
    pub participants: Vec<SequenceParticipant>,
    pub messages: Vec<SequenceMessage>,
    pub fragments: Vec<SequenceFragment>,
}

fn normalize_participant_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "actor" | "person" => "actor".to_string(),
        "participant" | "lifeline" | "object" => "participant".to_string(),
        other => other.to_string(),
    }
}

fn activation_events(
    seq: Option<&BTreeMap<String, Attr>>,
    body: Option<&BTreeMap<String, Attr>>,
) -> Vec<String> {
    let mut events = Vec::new();
    if let Some(seq) = seq {
        match seq.get("activation") {
            Some(Attr::Array(items)) => {
                for item in items {
                    if let Some(map) = as_dict(item) {
                        if let Some(action) = str_at(map, "action").or_else(|| str_at(map, "kind"))
                        {
                            events.push(action.to_string());
                        }
                    } else if let Attr::Str(action) = item {
                        events.push(action.clone());
                    }
                }
            }
            Some(Attr::Str(action)) => events.push(action.clone()),
            _ => {}
        }
    }
    if events.is_empty()
        && let Some(body) = body
        && let Some(Attr::Array(items)) = body.get("activations")
    {
        for item in items {
            if let Some(map) = as_dict(item) {
                if let Some(action) = str_at(map, "action").or_else(|| str_at(map, "kind")) {
                    events.push(action.to_string());
                }
            } else if let Attr::Str(action) = item {
                events.push(action.clone());
            }
        }
    }
    events
}

fn sequence_participant(node: &Operation) -> Option<SequenceParticipant> {
    let body = dict_at(&node.attrs, "body");
    let mermaid = dict_at(&node.attrs, "mermaid");
    let seq = node.attrs.get("sequence").and_then(as_dict);
    let seq_kind = seq.and_then(|map| str_at(map, "kind"));
    let body_kind = body.and_then(|map| str_at(map, "kind"));
    let is_participant = seq_kind == Some("participant")
        || seq.is_some_and(|map| map.contains_key("participant_kind"))
        || mermaid
            .and_then(|map| str_at(map, "participant_kind"))
            .is_some()
        || body
            .and_then(|map| str_at(map, "mermaid_participant_kind"))
            .is_some()
        || body_kind == Some("textusm-sequence-participant");
    if !is_participant {
        return None;
    }
    let raw_kind = seq
        .and_then(|map| str_at(map, "participant_kind"))
        .or_else(|| body.and_then(|map| str_at(map, "participant_kind")))
        .or_else(|| mermaid.and_then(|map| str_at(map, "participant_kind")))
        .or_else(|| body.and_then(|map| str_at(map, "mermaid_participant_kind")))
        .or_else(|| {
            node.attrs.get("element_kind").and_then(|attr| match attr {
                Attr::Str(kind) => Some(kind.as_str()),
                _ => None,
            })
        });
    let kind = raw_kind.map(normalize_participant_kind);
    let id = str_at(&node.attrs, "id").unwrap_or("").to_string();
    let label = node_label(node).unwrap_or(&id).to_string();
    Some(SequenceParticipant {
        id,
        label,
        kind,
        activation_events: activation_events(seq, body),
    })
}

fn normalize_message_kind(
    raw: Option<&str>,
    reply: bool,
    arrow: Option<&str>,
) -> SequenceMessageKind {
    let lower = raw.unwrap_or("").trim().to_ascii_lowercase();
    match lower.as_str() {
        "destroy" => SequenceMessageKind::Destroy,
        "found" => SequenceMessageKind::Found,
        "lost" => SequenceMessageKind::Lost,
        "async" => SequenceMessageKind::Async,
        "reply" => SequenceMessageKind::Reply,
        "" | "message" | "sync" => {
            if reply {
                SequenceMessageKind::Reply
            } else if arrow.is_some_and(|a| a.contains(')') || a.contains("->>")) {
                // Mermaid async arrows contain ')' ; PlantUML thin arrows '->>'.
                // Plain sync arrows ('->') remain Sync.
                if arrow.is_some_and(|a| a.contains(')')) {
                    SequenceMessageKind::Async
                } else {
                    SequenceMessageKind::Sync
                }
            } else {
                SequenceMessageKind::Sync
            }
        }
        other => SequenceMessageKind::Other(other.to_string()),
    }
}

fn sequence_message(
    edge: &Operation,
    fragment_ids: &BTreeSet<String>,
    value_ids: &BTreeMap<u32, String>,
) -> Option<SequenceMessage> {
    let seq = edge.attrs.get("sequence").and_then(as_dict)?;
    let body = dict_at(&edge.attrs, "body");
    let mermaid = dict_at(&edge.attrs, "mermaid");
    let arrow = str_at(seq, "arrow").map(str::to_string);
    let raw_kind = str_at(seq, "kind").map(str::to_string);
    let reply = bool_at(seq, "reply").unwrap_or(false);
    let destroy = bool_at(seq, "destroy").is_some() || raw_kind.as_deref() == Some("destroy");
    let fragment_id = body
        .and_then(|b| str_at(b, "fragment_id").map(str::to_string))
        .or_else(|| {
            body.and_then(|b| str_at(b, "mermaid_scope"))
                .or_else(|| mermaid.and_then(|b| str_at(b, "scope")))
                .filter(|scope| fragment_ids.contains(*scope))
                .map(str::to_string)
        });
    Some(SequenceMessage {
        id: str_at(&edge.attrs, "id").unwrap_or("").to_string(),
        source_id: edge
            .operands
            .first()
            .and_then(|value| value_ids.get(value))
            .cloned(),
        target_id: edge
            .operands
            .get(1)
            .and_then(|value| value_ids.get(value))
            .cloned(),
        label: str_at(&edge.attrs, "label").map(str::to_string),
        kind: normalize_message_kind(raw_kind.as_deref(), reply, arrow.as_deref()),
        kind_raw: raw_kind,
        arrow: arrow.clone(),
        reply,
        number: int_at(seq, "number"),
        activation: str_at(seq, "activation").map(str::to_string),
        destroy,
        fragment_id,
    })
}

fn sequence_fragment(cluster: &Operation) -> Option<SequenceFragment> {
    let fragment = cluster.attrs.get("fragment").and_then(as_dict)?;
    let kind = str_at(fragment, "kind")?.to_string();
    let guards = string_list(fragment, "guards");
    let operands = int_at(fragment, "operands").unwrap_or_else(|| (guards.len() as i64).max(1));
    Some(SequenceFragment {
        id: str_at(&cluster.attrs, "id")?.to_string(),
        label: str_at(&cluster.attrs, "label").map(str::to_string),
        kind,
        guards,
        operands,
        parent_id: str_at(&cluster.attrs, "parent_id").map(str::to_string),
    })
}

/// Map SSA result values to the `id` attribute of their defining op.
pub fn value_id_map(module: &Module) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    collect_value_ids(&module.ops, &mut map);
    map
}

/// Recursive helper for [`value_id_map`].
pub fn collect_value_ids(ops: &[Operation], map: &mut BTreeMap<u32, String>) {
    for op in ops {
        if let Some(Attr::Str(id)) = op.attrs.get("id") {
            for (value, _) in &op.results {
                map.insert(*value, id.clone());
            }
        }
        for region in &op.regions {
            collect_value_ids(&region.ops, map);
        }
    }
}

/// Resolve an edge operand endpoint to the defining op's `id`.
pub fn edge_endpoint_id<'a>(
    op: &Operation,
    index: usize,
    value_ids: &'a BTreeMap<u32, String>,
) -> Option<&'a str> {
    op.operands
        .get(index)
        .and_then(|value| value_ids.get(value))
        .map(String::as_str)
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

/// Extract the canonical sequence view (participants, messages, fragments)
/// from a verified module, harmonizing Mermaid/PlantUML/D2/TextUSM
/// conventions (`sequence` attr, dialect body markers, fragment metadata).
pub fn sequence_model(module: &Module) -> SequenceModel {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut fragments = Vec::new();
    for op in &ops {
        if has_interface(&op.name, OpInterfaceId::ElementOp)
            && matches!(op_kind(&op.name), Some(OpKind::DiagramCluster))
            && let Some(fragment) = sequence_fragment(op)
        {
            fragments.push(fragment);
        }
    }
    let fragment_ids: BTreeSet<String> = fragments.iter().map(|f| f.id.clone()).collect();
    let mut value_ids: BTreeMap<u32, String> = BTreeMap::new();
    for op in &ops {
        if let Some(Attr::Str(id)) = op.attrs.get("id") {
            for (value, _) in &op.results {
                value_ids.insert(*value, id.clone());
            }
        }
    }
    let mut participants = Vec::new();
    let mut messages = Vec::new();
    for op in &ops {
        if !has_interface(&op.name, OpInterfaceId::ElementOp) {
            continue;
        }
        match op_kind(&op.name) {
            Some(OpKind::DiagramNode) => {
                if let Some(participant) = sequence_participant(op) {
                    participants.push(participant);
                }
            }
            Some(OpKind::DiagramEdge) => {
                if let Some(message) = sequence_message(op, &fragment_ids, &value_ids) {
                    messages.push(message);
                }
            }
            _ => {}
        }
    }
    SequenceModel {
        participants,
        messages,
        fragments,
    }
}

// ---------------------------------------------------------------------------
// Relation / multiplicity / cardinality
// ---------------------------------------------------------------------------

/// Semantic cardinality normalized across Mermaid wording, UML ranges and
/// crowfoot symbols. `raw` always keeps the dialect's original spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cardinality {
    ExactlyOne,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
    /// Bare many marker (`*`, `n`, `m`) without an explicit lower bound.
    Many,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardinalityValue {
    pub semantic: Option<Cardinality>,
    pub raw: String,
}

impl CardinalityValue {
    fn new(raw: &str) -> Self {
        CardinalityValue {
            semantic: parse_cardinality(raw),
            raw: raw.to_string(),
        }
    }
}

fn parse_cardinality(raw: &str) -> Option<Cardinality> {
    let trimmed = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_ascii_lowercase()
        .replace(' ', "_");
    match trimmed.as_str() {
        "exactly_one" | "one" | "1" | "||" => Some(Cardinality::ExactlyOne),
        "zero_or_one" | "0..1" | "|o" | "o|" => Some(Cardinality::ZeroOrOne),
        "one_or_more" | "1..*" | "1..n" | "1..m" | "}|" | "|{" | "+" => {
            Some(Cardinality::OneOrMore)
        }
        "zero_or_more" | "0..*" | "0..n" | "0..m" | "}o" | "o{" => Some(Cardinality::ZeroOrMore),
        "*" | "many" | "n" | "m" => Some(Cardinality::Many),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelationInfo {
    /// Dialect `relation_kind` value as stored (semantic scope differs: UML
    /// relation kind for class diagrams; ER identifying line style or
    /// cardinality name in some ER frontends).
    pub relation_kind: Option<String>,
    /// Canonical UML relation kind if the stored value is in the shared UML
    /// vocabulary (association/aggregation/composition/generalization/
    /// realize/dependency/include/extend).
    pub uml_relation_kind: Option<String>,
    pub source: Option<CardinalityValue>,
    pub target: Option<CardinalityValue>,
    pub identifying: Option<bool>,
    pub notation: Option<String>,
}

fn first_str(body: Option<&BTreeMap<String, Attr>>, keys: &[&str]) -> Option<String> {
    let body = body?;
    keys.iter()
        .find_map(|key| str_at(body, key))
        .map(str::to_string)
}

const UML_RELATION_KINDS: &[&str] = &[
    "association",
    "aggregation",
    "composition",
    "generalization",
    "realize",
    "dependency",
    "include",
    "extend",
];

/// Extract canonical relation/cardinality view from a `diagram.edge`.
///
/// Harmonizes source/target cardinality key spellings:
/// - `source_cardinality` / `target_cardinality` (PlantUML crowfoot, canonical);
/// - `cardinality_source` / `cardinality_target` (Mermaid class);
/// - `cardinality_from` / `cardinality_to` (Mermaid ER);
/// - `source_multiplicity` / `target_multiplicity` (PlantUML class/object/state);
/// - `left_cardinality` / `right_cardinality` (TextUSM ER).
///
/// The raw spelling is preserved in [`CardinalityValue::raw`]; semantic
/// cardinality is filled only for unambiguous tokens. `relation_kind` is
/// preserved raw and additionally classified as `uml_relation_kind` only when
/// it belongs to the shared UML vocabulary (ER cardinality-named kinds such as
/// `one_to_many` intentionally do not become UML relation kinds).
pub fn relation_info(edge: &Operation) -> RelationInfo {
    let body = dict_at(&edge.attrs, "body");
    let relation_kind = str_at(&edge.attrs, "relation_kind")
        .map(str::to_string)
        .or_else(|| first_str(body, &["relation"]));
    let uml_relation_kind = relation_kind.as_ref().and_then(|kind| {
        let lower = kind.to_ascii_lowercase();
        UML_RELATION_KINDS
            .contains(&lower.as_str())
            .then_some(lower)
    });
    let source = first_str(
        body,
        &[
            "source_cardinality",
            "cardinality_source",
            "cardinality_from",
            "source_multiplicity",
            "left_cardinality",
        ],
    )
    .map(|raw| CardinalityValue::new(&raw));
    let target = first_str(
        body,
        &[
            "target_cardinality",
            "cardinality_target",
            "cardinality_to",
            "target_multiplicity",
            "right_cardinality",
        ],
    )
    .map(|raw| CardinalityValue::new(&raw));
    RelationInfo {
        relation_kind,
        uml_relation_kind,
        source,
        target,
        identifying: body.and_then(|b| bool_at(b, "identifying")),
        notation: first_str(body, &["erd_flavor"]),
    }
}

// ---------------------------------------------------------------------------
// Charts
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PieSlice {
    pub label: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartInfo {
    pub kind: String,
    pub title: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<ChartSeries>,
    pub slices: Vec<PieSlice>,
}

fn float_values(attr: &Attr) -> Vec<f64> {
    match attr {
        Attr::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Attr::Float(value) => Some(*value),
                Attr::Int(value) => Some(*value as f64),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn slices_from_array(attr: &Attr) -> Vec<PieSlice> {
    let mut out = Vec::new();
    if let Attr::Array(items) = attr {
        for item in items {
            if let Some(map) = as_dict(item)
                && let (Some(label), Some(value)) = (str_at(map, "label"), float_at(map, "value"))
            {
                out.push(PieSlice {
                    label: label.to_string(),
                    value,
                });
            }
        }
    }
    out
}

/// Extract canonical chart data from a `diagram.chart` operation.
///
/// Mermaid and PlantUML share `kind`/`categories`/`series`; pie slices are
/// normalized from Mermaid `slices`, PlantUML `data`, or `categories` + first
/// `series` values. Dialect-only chart payloads (gantt `tasks`, timeline
/// `periods`/`events`, sankey `flows`, ...) remain untouched in the op attrs.
pub fn chart_info(op: &Operation) -> Option<ChartInfo> {
    let chart = op.attrs.get("chart").and_then(as_dict)?;
    let kind = str_at(chart, "kind")
        .or_else(|| match op.attrs.get("chart_kind") {
            Some(Attr::Str(value)) => Some(value.as_str()),
            _ => None,
        })?
        .to_string();
    let title = str_at(&op.attrs, "title")
        .or_else(|| str_at(chart, "title"))
        .map(str::to_string);
    let categories = string_list(chart, "categories");
    let mut series = Vec::new();
    if let Some(Attr::Array(items)) = chart.get("series") {
        for item in items {
            if let Some(map) = as_dict(item) {
                series.push(ChartSeries {
                    name: str_at(map, "name").map(str::to_string),
                    kind: str_at(map, "kind").map(str::to_string),
                    values: map.get("values").map(float_values).unwrap_or_default(),
                });
            }
        }
    }
    let mut slices = chart
        .get("slices")
        .map(slices_from_array)
        .unwrap_or_default();
    if slices.is_empty()
        && let Some(data) = chart.get("data")
    {
        slices = slices_from_array(data);
    }
    if slices.is_empty()
        && !categories.is_empty()
        && let Some(first) = series.first()
        && first.values.len() == categories.len()
    {
        slices = categories
            .iter()
            .cloned()
            .zip(first.values.iter().copied())
            .map(|(label, value)| PieSlice { label, value })
            .collect();
    }
    Some(ChartInfo {
        kind,
        title,
        categories,
        series,
        slices,
    })
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    pub ty: Option<String>,
    pub keys: Vec<String>,
    pub raw: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableInfo {
    pub columns: Vec<TableColumn>,
    pub rows: Vec<Vec<String>>,
    pub header: bool,
    pub caption: Option<String>,
    pub notes: Option<String>,
}

fn table_column_from_attr(attr: &Attr) -> Option<TableColumn> {
    match attr {
        Attr::Str(name) => Some(TableColumn {
            name: name.clone(),
            ty: None,
            keys: Vec::new(),
            raw: Some(name.clone()),
        }),
        Attr::Dict(map) => {
            let field = entity_field_from_map(map)?;
            Some(TableColumn {
                name: field.name,
                ty: field.ty,
                keys: field.keys,
                raw: field.raw,
            })
        }
        _ => None,
    }
}

fn string_cell(attr: &Attr) -> String {
    match attr {
        Attr::Str(value) => value.clone(),
        Attr::Int(value) => value.to_string(),
        Attr::Float(value) => value.to_string(),
        Attr::Bool(value) => value.to_string(),
        _ => String::new(),
    }
}

/// Extract canonical table data from a `diagram.table` operation.
///
/// PlantUML salt/table, PaperDraw tables and TextUSM tables all emit
/// `table.columns` (string or field dicts), `table.rows` (arrays of strings),
/// `table.header`, and optional `caption`/`notes`.
pub fn table_info(op: &Operation) -> Option<TableInfo> {
    let table = op.attrs.get("table").and_then(as_dict)?;
    let columns = match table.get("columns") {
        Some(Attr::Array(items)) => items.iter().filter_map(table_column_from_attr).collect(),
        _ => Vec::new(),
    };
    let rows = match table.get("rows") {
        Some(Attr::Array(items)) => items
            .iter()
            .map(|row| match row {
                Attr::Array(cells) => cells.iter().map(string_cell).collect(),
                other => vec![string_cell(other)],
            })
            .collect(),
        _ => Vec::new(),
    };
    let header = bool_at(table, "header").unwrap_or(!columns.is_empty());
    Some(TableInfo {
        columns,
        rows,
        header,
        caption: str_at(table, "caption").map(str::to_string),
        notes: str_at(table, "notes").map(str::to_string),
    })
}

// ---------------------------------------------------------------------------
// Label format
// ---------------------------------------------------------------------------

/// Canonical label markup format shared where semantics agree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelFormat {
    Plain,
    Markdown,
    Html,
    /// Graphviz record-language label (DOT-specific).
    Record,
    /// Dialect-specific block/markup tag (e.g. D2 `block:tex`).
    Other(String),
}

/// Look up one resolved DOT attribute value from a typed bridge dictionary
/// (`dot_node`/`dot_edge`).  The bridge stores the original cgraph AttrList as
/// an array of `{name,value,print,html}` records, preserving defaults and
/// flags; this accessor is the derived read path for semantic fields.
pub fn dot_attribute<'a>(
    op: &'a crate::model::Operation,
    bridge: &str,
    key: &str,
) -> Option<&'a str> {
    let map = dict_at(&op.attrs, bridge)?;
    let Attr::Array(items) = map.get("attributes")? else {
        return None;
    };
    for item in items {
        let Attr::Dict(entry) = item else {
            continue;
        };
        if str_at(entry, "name") == Some(key) {
            return str_at(entry, "value");
        }
    }
    None
}

fn dot_attribute_in<'a>(attr: Option<&'a Attr>, key: &str) -> Option<&'a str> {
    let Attr::Array(items) = attr? else {
        return None;
    };
    for item in items {
        let Attr::Dict(entry) = item else {
            continue;
        };
        if str_at(entry, "name") == Some(key) {
            return str_at(entry, "value");
        }
    }
    None
}

/// Resolved cluster/graph attribute (`dot_graph.own_attributes` then
/// `dot_graph.graph_attributes`).
pub fn dot_graph_attribute<'a>(op: &'a crate::model::Operation, key: &'a str) -> Option<&'a str> {
    let map = dict_at(&op.attrs, "dot_graph")?;
    dot_attribute_in(map.get("own_attributes"), key)
        .or_else(|| dot_attribute_in(map.get("graph_attributes"), key))
}

/// Semantic cluster label: the explicit attr, else the resolved DOT graph label.
pub fn cluster_label(op: &crate::model::Operation) -> Option<&str> {
    str_at(&op.attrs, "label").or_else(|| dot_graph_attribute(op, "label"))
}

/// Resolved node attribute (`dot_node.attributes`).
pub fn dot_node_attribute<'a>(op: &'a crate::model::Operation, key: &'a str) -> Option<&'a str> {
    dot_attribute(op, "dot_node", key)
}

/// Resolved edge attribute (`dot_edge.attributes`).
pub fn dot_edge_attribute<'a>(op: &'a crate::model::Operation, key: &'a str) -> Option<&'a str> {
    dot_attribute(op, "dot_edge", key)
}

/// Semantic node label: the explicit attr, else the resolved DOT `label`.
pub fn node_label(op: &crate::model::Operation) -> Option<&str> {
    str_at(&op.attrs, "label").or_else(|| dot_node_attribute(op, "label"))
}

/// Semantic edge label: the explicit attr, else the resolved DOT `label`.
pub fn edge_label(op: &crate::model::Operation) -> Option<&str> {
    str_at(&op.attrs, "label").or_else(|| dot_edge_attribute(op, "label"))
}

fn parse_label_format(raw: &str) -> LabelFormat {
    match raw.trim().to_ascii_lowercase().as_str() {
        "plain" | "quoted" | "array" => LabelFormat::Plain,
        "markdown" | "md" => LabelFormat::Markdown,
        "html" => LabelFormat::Html,
        "record" => LabelFormat::Record,
        other => LabelFormat::Other(other.to_string()),
    }
}

/// Extract canonical label markup format from `metadata`/`body` keys
/// (`dot_label_kind`, `d2_label_kind`).
pub fn label_format(op: &Operation) -> Option<LabelFormat> {
    let key = |map: Option<&BTreeMap<String, Attr>>, names: &[&str]| -> Option<String> {
        let map = map?;
        names
            .iter()
            .find_map(|key| str_at(map, key))
            .map(str::to_string)
    };
    let metadata = dict_at(&op.attrs, "metadata");
    let dot_node = dict_at(&op.attrs, "dot_node");
    let dot_edge = dict_at(&op.attrs, "dot_edge");
    let d2_node = dict_at(&op.attrs, "d2_node");
    let body = dict_at(&op.attrs, "body");
    let raw = key(metadata, &["dot_label_kind", "label_kind", "label_format"])
        .or_else(|| key(dot_node, &["label_kind"]))
        .or_else(|| key(dot_edge, &["label_kind"]))
        .or_else(|| key(d2_node, &["label_kind"]))
        .or_else(|| {
            key(
                body,
                &[
                    "dot_label_kind",
                    "d2_label_kind",
                    "label_kind",
                    "label_format",
                ],
            )
        })?;
    Some(parse_label_format(&raw))
}
