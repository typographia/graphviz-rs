#![allow(dead_code)]
/// A parsed JSON value (recursive tree structure).
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

/// Top-level JSON diagram: the entire parsed JSON document.
#[derive(Debug, Clone)]
pub struct JsonDiagram {
    pub root: JsonValue,
}

impl JsonValue {
    /// Returns true if this value is a container (object or array).
    pub fn is_container(&self) -> bool {
        matches!(self, JsonValue::Object(_) | JsonValue::Array(_))
    }

    /// Returns a human-readable type label for display.
    pub fn type_label(&self) -> &str {
        match self {
            JsonValue::Null => "null",
            JsonValue::Bool(_) => "bool",
            JsonValue::Number(_) => "number",
            JsonValue::Str(_) => "string",
            JsonValue::Array(_) => "array",
            JsonValue::Object(_) => "object",
        }
    }

    /// Format this value as a display string (for leaf nodes).
    pub fn display_value(&self) -> String {
        match self {
            JsonValue::Null => "null".to_string(),
            JsonValue::Bool(b) => b.to_string(),
            JsonValue::Number(n) => {
                if *n == (*n as i64) as f64 && n.is_finite() {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            JsonValue::Str(s) => format!("\"{s}\""),
            JsonValue::Array(_) => "[ ... ]".to_string(),
            JsonValue::Object(_) => "{ ... }".to_string(),
        }
    }
}
