//! Typed draw.path path segments (`PathDataAttr`).
//!
//! A path is a non-empty list of `(cmd, args)` segments; the SVG renderer
//! validates command arity and coordinate finiteness before formatting the
//! canonical `d` attribute.

use crate::model::Attr;
use std::collections::BTreeMap;

/// One path command with its numeric arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct PathSegment {
    pub cmd: char,
    pub args: Vec<f64>,
}

impl PathSegment {
    pub fn new(cmd: char, args: Vec<f64>) -> PathSegment {
        PathSegment { cmd, args }
    }
}

fn arg_count(cmd: char) -> Option<usize> {
    match cmd.to_ascii_uppercase() {
        'M' | 'L' | 'T' => Some(2),
        'H' | 'V' => Some(1),
        'C' => Some(6),
        'S' | 'Q' => Some(4),
        'A' => Some(7),
        'Z' => Some(0),
        _ => None,
    }
}

/// Encode typed segments into the schema `path_data` dictionary.
pub fn encode(segments: &[PathSegment]) -> Attr {
    let items = segments
        .iter()
        .map(|segment| {
            let mut map = BTreeMap::new();
            map.insert("cmd".to_string(), Attr::str(segment.cmd.to_string()));
            map.insert(
                "args".to_string(),
                Attr::Array(segment.args.iter().map(|&v| Attr::float(v)).collect()),
            );
            Attr::Dict(map)
        })
        .collect();
    let mut map = BTreeMap::new();
    map.insert("segments".to_string(), Attr::Array(items));
    Attr::Dict(map)
}

/// Decode a `path_data` dictionary into typed segments.
pub fn decode(attr: &Attr) -> Result<Vec<PathSegment>, String> {
    let Attr::Dict(map) = attr else {
        return Err("path data expects a path_data dictionary".to_string());
    };
    if map.len() != 1 {
        return Err("path data has undeclared keys".to_string());
    }
    let Some(Attr::Array(items)) = map.get("segments") else {
        return Err("path data requires a segments list".to_string());
    };
    let mut segments = Vec::with_capacity(items.len());
    for item in items {
        let Attr::Dict(segment) = item else {
            return Err("path segment expects a dictionary".to_string());
        };
        if segment.len() != 2 {
            return Err("path segment has undeclared keys".to_string());
        }
        let Some(Attr::Str(cmd)) = segment.get("cmd") else {
            return Err("path segment requires a cmd string".to_string());
        };
        let mut chars = cmd.chars();
        let Some(c) = chars.next() else {
            return Err("path segment cmd is empty".to_string());
        };
        if chars.next().is_some() {
            return Err("path segment cmd must be one character".to_string());
        }
        let Some(Attr::Array(args)) = segment.get("args") else {
            return Err("path segment requires an args list".to_string());
        };
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let Attr::Float(v) = arg else {
                return Err("path segment args must be numbers".to_string());
            };
            values.push(*v);
        }
        segments.push(PathSegment::new(c, values));
    }
    Ok(segments)
}

/// Validate segment vocabulary, arity, initial moveto and finiteness.
pub fn validate(segments: &[PathSegment]) -> Result<(), String> {
    let Some(first) = segments.first() else {
        return Err("path data is empty".to_string());
    };
    if !matches!(first.cmd, 'M' | 'm') {
        return Err("path data must start with a moveto (M/m) command".to_string());
    }
    for segment in segments {
        let Some(expected) = arg_count(segment.cmd) else {
            return Err(format!(
                "path data contains unsupported command '{}'",
                segment.cmd
            ));
        };
        if segment.args.len() != expected {
            return Err(format!(
                "path command '{}' expects {expected} coordinates, got {}",
                segment.cmd,
                segment.args.len()
            ));
        }
        if segment.args.iter().any(|v| !v.is_finite()) {
            return Err("path data contains a non-finite coordinate".to_string());
        }
    }
    Ok(())
}

/// Format typed segments as the canonical SVG `d` attribute.
pub fn to_svg_d(segments: &[PathSegment]) -> Result<String, String> {
    validate(segments)?;
    let mut out = String::new();
    for segment in segments {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(segment.cmd);
        for &arg in &segment.args {
            out.push(' ');
            out.push_str(&format!("{arg}"));
        }
    }
    Ok(out)
}
