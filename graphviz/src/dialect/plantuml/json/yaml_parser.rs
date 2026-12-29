
use super::model::{JsonDiagram, JsonValue};

type Result<T> = std::result::Result<T, String>;

/// Parse a PlantUML YAML diagram source into a `JsonDiagram`.
///
/// Extracts the content between `@startyaml` / `@endyaml`, then parses
/// the YAML with a hand-written indentation-based parser.
pub fn parse_yaml_diagram(source: &str) -> Result<JsonDiagram> {
    let block = super::extract_block(source).unwrap_or_else(|| source.to_string());

    debug!("parse_yaml_diagram: block length = {}", block.len());

    let trimmed = block.trim();
    if trimmed.is_empty() {
        return Err("empty YAML block".to_string());
    }

    let lines: Vec<&str> = trimmed.lines().collect();
    let mut parser = YamlParser::new(&lines);
    let root = parser.parse_root()?;

    debug!(
        "parse_yaml_diagram: parsed root type = {}",
        root.type_label()
    );
    Ok(JsonDiagram { root })
}

// ---------------------------------------------------------------------------
// Hand-written YAML parser
// ---------------------------------------------------------------------------

struct YamlParser<'a> {
    lines: &'a [&'a str],
    pos: usize,
}

impl<'a> YamlParser<'a> {
    fn new(lines: &'a [&'a str]) -> Self {
        Self { lines, pos: 0 }
    }

    /// Returns the current line number (1-based) for error reporting.
    fn current_line_number(&self) -> usize {
        self.pos + 1
    }

    /// Create a parse error at the current position.
    fn err(&self, message: String) -> String {
        let column = self.lines.get(self.pos).map_or(1, |line| {
            let indent = line.len() - line.trim_start().len();
            indent + 1
        });
        format!("line {}, column {column}: {message}", self.current_line_number())
    }

    /// Skip blank lines and comment lines (starting with #).
    fn skip_blank_and_comments(&mut self) {
        while self.pos < self.lines.len() {
            let trimmed = self.lines[self.pos].trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Compute the indentation level (number of leading spaces) for a line.
    fn indent_of(line: &str) -> usize {
        line.len() - line.trim_start().len()
    }

    /// Parse the root value of the YAML document.
    fn parse_root(&mut self) -> Result<JsonValue> {
        self.skip_blank_and_comments();

        if self.pos >= self.lines.len() {
            return Err(self.err("unexpected end of YAML input".to_string()));
        }

        // Check for document start marker
        if self.lines[self.pos].trim() == "---" {
            self.pos += 1;
            self.skip_blank_and_comments();
        }

        if self.pos >= self.lines.len() {
            return Err(self.err("unexpected end of YAML input after ---".to_string()));
        }

        let trimmed = self.lines[self.pos].trim();

        // Detect root type
        if trimmed.starts_with("- ") || trimmed == "-" {
            // Root is a list
            let indent = Self::indent_of(self.lines[self.pos]);
            self.parse_list(indent)
        } else if trimmed.starts_with('[') {
            // Inline flow sequence
            self.parse_flow_value(trimmed)
        } else if trimmed.starts_with('{') {
            // Inline flow mapping
            self.parse_flow_value(trimmed)
        } else {
            // Root is a mapping
            let indent = Self::indent_of(self.lines[self.pos]);
            self.parse_mapping(indent)
        }
    }

    /// Parse a YAML mapping at the given indentation level.
    fn parse_mapping(&mut self, base_indent: usize) -> Result<JsonValue> {
        let mut entries: Vec<(String, JsonValue)> = Vec::new();

        loop {
            self.skip_blank_and_comments();

            if self.pos >= self.lines.len() {
                break;
            }

            let line = self.lines[self.pos];
            let indent = Self::indent_of(line);

            // If indentation is less than base, we've left this mapping
            if indent < base_indent {
                break;
            }

            // If indentation is greater, that's an error (unexpected indent)
            if indent > base_indent {
                break;
            }

            let trimmed = line.trim();

            // A list item at this indent means we've left the mapping
            if trimmed.starts_with("- ") || trimmed == "-" {
                break;
            }

            // Parse key: value
            if let Some((key, rest)) = split_key_value(trimmed) {
                trace!(
                    "parse_mapping: key={:?} rest={:?} at line {}",
                    key,
                    rest,
                    self.current_line_number()
                );
                self.pos += 1;

                let value = if rest.is_empty() {
                    // Value is on next line(s), could be a nested mapping or list
                    self.skip_blank_and_comments();
                    if self.pos < self.lines.len() {
                        let next_indent = Self::indent_of(self.lines[self.pos]);
                        let next_trimmed = self.lines[self.pos].trim();

                        if next_indent > base_indent {
                            if next_trimmed.starts_with("- ") || next_trimmed == "-" {
                                self.parse_list(next_indent)?
                            } else {
                                self.parse_mapping(next_indent)?
                            }
                        } else {
                            // Empty value -> null
                            JsonValue::Null
                        }
                    } else {
                        JsonValue::Null
                    }
                } else {
                    self.parse_scalar(rest)?
                };

                entries.push((key, value));
            } else {
                return Err(self.err(format!("expected key-value pair, got: {trimmed}")));
            }
        }

        Ok(JsonValue::Object(entries))
    }

    /// Parse a YAML list at the given indentation level.
    fn parse_list(&mut self, base_indent: usize) -> Result<JsonValue> {
        let mut items: Vec<JsonValue> = Vec::new();

        loop {
            self.skip_blank_and_comments();

            if self.pos >= self.lines.len() {
                break;
            }

            let line = self.lines[self.pos];
            let indent = Self::indent_of(line);

            if indent < base_indent {
                break;
            }

            if indent > base_indent {
                break;
            }

            let trimmed = line.trim();

            if !trimmed.starts_with("- ") && trimmed != "-" {
                break;
            }

            // Remove the "- " prefix
            let rest = if trimmed == "-" { "" } else { &trimmed[2..] };
            let rest = rest.trim();

            trace!(
                "parse_list: item rest={:?} at line {}",
                rest,
                self.current_line_number()
            );
            self.pos += 1;

            if rest.is_empty() {
                // Nested block under this list item
                self.skip_blank_and_comments();
                if self.pos < self.lines.len() {
                    let next_indent = Self::indent_of(self.lines[self.pos]);
                    let next_trimmed = self.lines[self.pos].trim();

                    if next_indent > base_indent {
                        if next_trimmed.starts_with("- ") || next_trimmed == "-" {
                            items.push(self.parse_list(next_indent)?);
                        } else {
                            items.push(self.parse_mapping(next_indent)?);
                        }
                    } else {
                        items.push(JsonValue::Null);
                    }
                } else {
                    items.push(JsonValue::Null);
                }
            } else if rest.contains(": ") || rest.ends_with(':') {
                // List item is an inline mapping key, e.g. "- name: Alice"
                // We need to parse this as a mapping entry, possibly followed by
                // more entries at a deeper indent
                let item_indent = base_indent + 2;
                let mut inline_entries: Vec<(String, JsonValue)> = Vec::new();

                // Parse the inline key-value
                if let Some((key, val_str)) = split_key_value(rest) {
                    let value = if val_str.is_empty() {
                        // Value on next lines
                        self.skip_blank_and_comments();
                        if self.pos < self.lines.len() {
                            let next_indent = Self::indent_of(self.lines[self.pos]);
                            let next_trimmed = self.lines[self.pos].trim();
                            if next_indent > base_indent {
                                if next_trimmed.starts_with("- ") || next_trimmed == "-" {
                                    self.parse_list(next_indent)?
                                } else {
                                    self.parse_mapping(next_indent)?
                                }
                            } else {
                                JsonValue::Null
                            }
                        } else {
                            JsonValue::Null
                        }
                    } else {
                        self.parse_scalar(val_str)?
                    };
                    inline_entries.push((key, value));
                }

                // Check for continuation entries at the item_indent level
                loop {
                    self.skip_blank_and_comments();
                    if self.pos >= self.lines.len() {
                        break;
                    }
                    let next_line = self.lines[self.pos];
                    let next_indent = Self::indent_of(next_line);
                    if next_indent < item_indent {
                        break;
                    }
                    if next_indent > item_indent {
                        break;
                    }
                    let next_trimmed = next_line.trim();
                    if next_trimmed.starts_with("- ") || next_trimmed == "-" {
                        break;
                    }
                    if let Some((key, val_str)) = split_key_value(next_trimmed) {
                        self.pos += 1;
                        let value = if val_str.is_empty() {
                            self.skip_blank_and_comments();
                            if self.pos < self.lines.len() {
                                let ni = Self::indent_of(self.lines[self.pos]);
                                let nt = self.lines[self.pos].trim();
                                if ni > item_indent {
                                    if nt.starts_with("- ") || nt == "-" {
                                        self.parse_list(ni)?
                                    } else {
                                        self.parse_mapping(ni)?
                                    }
                                } else {
                                    JsonValue::Null
                                }
                            } else {
                                JsonValue::Null
                            }
                        } else {
                            self.parse_scalar(val_str)?
                        };
                        inline_entries.push((key, value));
                    } else {
                        break;
                    }
                }

                items.push(JsonValue::Object(inline_entries));
            } else {
                // Simple scalar list item
                items.push(self.parse_scalar(rest)?);
            }
        }

        Ok(JsonValue::Array(items))
    }

    /// Parse a scalar value from a string.
    ///
    /// Java's YAML parser stores ALL scalars as raw strings via
    /// `MonomorphToJson.convert()` which calls `Json.value(String)`.
    /// We replicate this: unquoted scalars (including numbers, booleans,
    /// null) become `JsonValue::Str` with their original text.
    /// Only flow collections `[...]` / `{...}` and quoted strings get
    /// special handling.
    fn parse_scalar(&self, s: &str) -> Result<JsonValue> {
        let s = s.trim();

        // Flow sequence
        if s.starts_with('[') && s.ends_with(']') {
            return self.parse_flow_value(s);
        }

        // Flow mapping
        if s.starts_with('{') && s.ends_with('}') {
            return self.parse_flow_value(s);
        }

        // Null — empty value only
        if s.is_empty() {
            return Ok(JsonValue::Null);
        }

        // Quoted string (single or double)
        if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
            let inner = &s[1..s.len() - 1];
            return Ok(JsonValue::Str(unescape_string(inner)));
        }

        // Everything else is a raw string — matches Java behavior
        Ok(JsonValue::Str(s.to_string()))
    }

    /// Parse a flow-style value (inline JSON-like syntax).
    fn parse_flow_value(&self, s: &str) -> Result<JsonValue> {
        let s = s.trim();

        if s.starts_with('[') && s.ends_with(']') {
            let inner = s[1..s.len() - 1].trim();
            if inner.is_empty() {
                return Ok(JsonValue::Array(vec![]));
            }
            let parts = split_flow_items(inner);
            let mut items = Vec::new();
            for part in parts {
                items.push(self.parse_scalar(part.trim())?);
            }
            return Ok(JsonValue::Array(items));
        }

        if s.starts_with('{') && s.ends_with('}') {
            let inner = s[1..s.len() - 1].trim();
            if inner.is_empty() {
                return Ok(JsonValue::Object(vec![]));
            }
            let parts = split_flow_items(inner);
            let mut entries = Vec::new();
            for part in parts {
                let part = part.trim();
                if let Some((key, val)) = split_key_value(part) {
                    entries.push((key, self.parse_scalar(val)?));
                }
            }
            return Ok(JsonValue::Object(entries));
        }

        self.parse_scalar(s)
    }
}

// ---------------------------------------------------------------------------
// Helper functions
// ---------------------------------------------------------------------------

/// Split a "key: value" line into (key, value_str).
/// Returns None if no colon is found.
fn split_key_value(line: &str) -> Option<(String, &str)> {
    // Handle quoted keys
    if let Some(after_dq) = line.strip_prefix('"') {
        if let Some(end_quote) = after_dq.find('"') {
            let key = &after_dq[..end_quote];
            let rest = &after_dq[end_quote + 1..]; // skip closing quote
            let rest = rest.trim_start();
            if let Some(after_colon) = rest.strip_prefix(':') {
                let val = after_colon.trim();
                return Some((key.to_string(), val));
            }
        }
        return None;
    }
    if let Some(after_sq) = line.strip_prefix('\'') {
        if let Some(end_quote) = after_sq.find('\'') {
            let key = &after_sq[..end_quote];
            let rest = &after_sq[end_quote + 1..];
            let rest = rest.trim_start();
            if let Some(after_colon) = rest.strip_prefix(':') {
                let val = after_colon.trim();
                return Some((key.to_string(), val));
            }
        }
        return None;
    }

    // Unquoted key: find the first ": " or trailing ":"
    if let Some(colon_pos) = line.find(':') {
        let key = line[..colon_pos].trim();
        let val = line[colon_pos + 1..].trim();
        if key.is_empty() {
            return None;
        }
        Some((key.to_string(), val))
    } else {
        None
    }
}

/// Unescape a quoted string (basic escape sequences).
fn unescape_string(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => result.push('\n'),
                Some('t') => result.push('\t'),
                Some('r') => result.push('\r'),
                Some('\\') => result.push('\\'),
                Some('"') => result.push('"'),
                Some('\'') => result.push('\''),
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                }
                None => result.push('\\'),
            }
        } else {
            result.push(ch);
        }
    }
    result
}

/// Split flow-style items by commas, respecting nesting of brackets/braces.
fn split_flow_items(s: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut depth = 0;
    let mut start = 0;

    for (i, ch) in s.char_indices() {
        match ch {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&s[start..]);
    items
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
