//! Typed draw.path path segments (`PathDataAttr`).
//!
//! A path is a non-empty list of `(cmd, args)` segments; the SVG renderer
//! validates command arity and coordinate finiteness before formatting the
//! canonical `d` attribute.

use crate::model::Attr;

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

fn format_segments(segments: &[PathSegment]) -> String {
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
    out
}

/// Encode typed segments into the compact `path_data` byte representation.
pub fn encode(segments: &[PathSegment]) -> Attr {
    Attr::Bytes(format_segments(segments).into_bytes())
}

/// Decode a `path_data` byte payload into typed segments.
pub fn decode(attr: &Attr) -> Result<Vec<PathSegment>, String> {
    let Attr::Bytes(bytes) = attr else {
        return Err("path data expects bytes".to_string());
    };
    let text = std::str::from_utf8(bytes).map_err(|_| "path data is not UTF-8".to_string())?;
    let mut segments: Vec<PathSegment> = Vec::new();
    for token in text.split_whitespace() {
        let mut chars = token.chars();
        let first = chars.next().unwrap();
        if first.is_ascii_alphabetic() && chars.next().is_none() {
            segments.push(PathSegment::new(first, Vec::new()));
        } else {
            let Some(segment) = segments.last_mut() else {
                return Err("path data number before command".to_string());
            };
            let value: f64 = token
                .parse()
                .map_err(|_| format!("invalid path number '{token}'"))?;
            segment.args.push(value);
        }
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
    Ok(format_segments(segments))
}
