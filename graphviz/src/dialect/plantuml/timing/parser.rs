use super::model::{
    TimingConstraint, TimingDiagram, TimingMessage, TimingNote, TimingParticipant,
    TimingParticipantKind, TimingStateChange,
};

type Result<T> = std::result::Result<T, String>;

/// Parser mode for skipping multi-line blocks
#[derive(Debug)]
enum ParseMode {
    Normal,
    StyleBlock,
    SkinparamBlock,
}

/// Parse a timing diagram source into the TimingDiagram IR.
///
/// All relative time offsets (`@+N`) are resolved to absolute values
/// during parsing.
pub fn parse_timing_diagram(source: &str) -> Result<TimingDiagram> {
    let block = super::extract_block(source).unwrap_or_else(|| source.to_string());

    let mut participants: Vec<TimingParticipant> = Vec::new();
    let mut state_changes: Vec<TimingStateChange> = Vec::new();
    let mut messages: Vec<TimingMessage> = Vec::new();
    let mut constraints: Vec<TimingConstraint> = Vec::new();
    let mut notes: Vec<TimingNote> = Vec::new();

    let mut current_time: i64 = 0;
    let mut current_participant_context: Option<String> = None;
    let mut mode = ParseMode::Normal;
    let mut in_note_block = false;
    let mut note_block_position = String::new();
    let mut note_block_target: Option<String> = None;
    let mut note_block_lines: Vec<String> = Vec::new();

    for (_line_num, line) in block.lines().enumerate() {
        let _line_num = _line_num + 1;
        let trimmed = line.trim();

        // Handle multi-line block skipping
        match mode {
            ParseMode::StyleBlock => {
                if trimmed == "</style>" {
                    tm_debug!("line {_line_num}: end <style> block");
                    mode = ParseMode::Normal;
                }
                continue;
            }
            ParseMode::SkinparamBlock => {
                if trimmed == "}" {
                    tm_debug!("line {_line_num}: end skinparam block");
                    mode = ParseMode::Normal;
                }
                continue;
            }
            ParseMode::Normal => {}
        }

        // Skip empty lines and comments
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }

        // Skip <style> blocks
        if trimmed.starts_with("<style>") {
            tm_debug!("line {_line_num}: entering <style> block");
            if !trimmed.contains("</style>") {
                mode = ParseMode::StyleBlock;
            }
            continue;
        }

        // Skip skinparam lines
        if trimmed.starts_with("skinparam ") {
            tm_debug!("line {_line_num}: skinparam (skipped): {trimmed}");
            if trimmed.contains('{') && !trimmed.contains('}') {
                mode = ParseMode::SkinparamBlock;
            }
            continue;
        }

        // Skip other known noise
        if trimmed.starts_with("hide ")
            || trimmed.starts_with("show ")
            || trimmed.starts_with("scale ")
            || trimmed.starts_with("title ")
            || trimmed.starts_with("header ")
            || trimmed.starts_with("footer ")
            || trimmed.starts_with("legend")
        {
            continue;
        }

        // Handle multi-line note accumulation
        if in_note_block {
            if trimmed == "end note" || trimmed == "endnote" {
                let text = note_block_lines.join("\n");
                tm_debug!("line {_line_num}: end note block, text={text:?}");
                notes.push(TimingNote {
                    text,
                    position: note_block_position.clone(),
                    target: note_block_target.take(),
                });
                note_block_lines.clear();
                in_note_block = false;
            } else {
                note_block_lines.push(trimmed.to_string());
            }
            continue;
        }

        // Parse participant declarations: robust "Name" as ALIAS
        if let Some(p) = try_parse_participant(trimmed) {
            tm_debug!(
                "line {}: participant {:?} (alias={:?}, kind={:?})",
                _line_num, p.name, p.alias, p.kind
            );
            participants.push(p);
            continue;
        }

        // Parse time marker: @0, @+100, @ALIAS
        if let Some(time_or_ctx) = try_parse_time_marker(trimmed, &participants) {
            match time_or_ctx {
                TimeMarkerResult::AbsoluteTime(t) => {
                    tm_debug!("line {_line_num}: time marker -> absolute {t}");
                    current_time = t;
                    current_participant_context = None;
                }
                TimeMarkerResult::RelativeTime(offset) => {
                    current_time += offset;
                    tm_debug!(
                        "line {_line_num}: time marker -> relative +{offset}, now={current_time}"
                    );
                    current_participant_context = None;
                }
                TimeMarkerResult::ParticipantContext(alias) => {
                    tm_debug!("line {_line_num}: participant context -> {alias}");
                    current_participant_context = Some(alias);
                }
            }
            continue;
        }

        // Parse constraint: @TIME1 <-> @TIME2 : label (within participant context)
        if let Some(c) = try_parse_constraint(trimmed, &current_participant_context) {
            tm_debug!(
                "line {}: constraint on {:?} from {} to {}: {}",
                _line_num, c.participant, c.start_time, c.end_time, c.label
            );
            constraints.push(c);
            continue;
        }

        // Parse message: FROM -> TO : label  or  FROM -> TO@+OFFSET : label
        if let Some(msg) = try_parse_message(trimmed, current_time) {
            tm_debug!(
                "line {}: message {} -> {} at {}->{}: {}",
                _line_num, msg.from, msg.to, msg.from_time, msg.to_time, msg.label
            );
            messages.push(msg);
            continue;
        }

        // Parse state change: ALIAS is STATE
        if let Some(sc) = try_parse_state_change(trimmed, current_time) {
            tm_debug!(
                "line {}: state change {} -> {} at {}",
                _line_num, sc.participant, sc.state, sc.time
            );
            state_changes.push(sc);
            continue;
        }

        // Note parsing: `note on Participant : text` or `note top/bottom of Participant : text`
        if let Some(note_result) = try_parse_timing_note(trimmed) {
            match note_result {
                TimingNoteParseResult::SingleLine(note) => {
                    tm_debug!("line {}: single-line note for {:?}", _line_num, note.target);
                    notes.push(note);
                }
                TimingNoteParseResult::MultiLineStart { position, target } => {
                    tm_debug!("line {_line_num}: start multi-line note for {target:?}");
                    in_note_block = true;
                    note_block_position = position;
                    note_block_target = target;
                    note_block_lines.clear();
                }
            }
            continue;
        }

        tm_debug!("line {_line_num}: unrecognized timing syntax: {trimmed}");
    }

    tm_debug!(
        "parsed timing diagram: {} participants, {} state_changes, {} messages, {} constraints",
        participants.len(),
        state_changes.len(),
        messages.len(),
        constraints.len()
    );

    Ok(TimingDiagram {
        participants,
        state_changes,
        messages,
        constraints,
        notes,
    })
}

// ── Time marker parsing ─────────────────────────────────────────────

enum TimeMarkerResult {
    AbsoluteTime(i64),
    RelativeTime(i64),
    ParticipantContext(String),
}

fn try_parse_time_marker(
    trimmed: &str,
    participants: &[TimingParticipant],
) -> Option<TimeMarkerResult> {
    // Must start with '@' and be a standalone time marker (not a constraint line)
    if !trimmed.starts_with('@') {
        return None;
    }

    let rest = trimmed[1..].trim();

    // Constraint lines contain `<->`, skip them
    if rest.contains("<->") {
        return None;
    }

    // @+OFFSET (relative time)
    if let Some(num_str) = rest.strip_prefix('+') {
        let num_str = num_str.trim();
        if let Ok(offset) = num_str.parse::<i64>() {
            return Some(TimeMarkerResult::RelativeTime(offset));
        }
    }

    // @NUMBER (absolute time)
    if let Ok(t) = rest.parse::<i64>() {
        return Some(TimeMarkerResult::AbsoluteTime(t));
    }

    // @ALIAS (participant context switch)
    let alias = rest.to_string();
    let is_participant = participants.iter().any(|p| p.id() == alias);
    if is_participant {
        return Some(TimeMarkerResult::ParticipantContext(alias));
    }

    None
}

// ── Participant parsing ─────────────────────────────────────────────

fn try_parse_participant(trimmed: &str) -> Option<TimingParticipant> {
    // Pattern: robust "Name" as ALIAS
    //          concise "Name" as ALIAS
    //          robust "Name"
    //          concise "Name"
    let kind = if trimmed.starts_with("robust ") {
        TimingParticipantKind::Robust
    } else if trimmed.starts_with("concise ") {
        TimingParticipantKind::Concise
    } else {
        return None;
    };

    let after_keyword = if kind == TimingParticipantKind::Robust {
        trimmed["robust ".len()..].trim()
    } else {
        trimmed["concise ".len()..].trim()
    };

    // Extract quoted name
    if let Some(after_open_quote) = after_keyword.strip_prefix('"') {
        if let Some(end_quote) = after_open_quote.find('"') {
            let name = after_open_quote[..end_quote].to_string();
            let remainder = after_open_quote[end_quote + 1..].trim();

            let alias = remainder
                .strip_prefix("as ")
                .map(|rest| rest.trim().to_string());

            return Some(TimingParticipant { name, alias, kind });
        }
    }

    // Unquoted name (no spaces)
    let parts: Vec<&str> = after_keyword.splitn(3, ' ').collect();
    match parts.len() {
        1 => Some(TimingParticipant {
            name: parts[0].to_string(),
            alias: None,
            kind,
        }),
        3 if parts[1] == "as" => Some(TimingParticipant {
            name: parts[0].to_string(),
            alias: Some(parts[2].to_string()),
            kind,
        }),
        _ => None,
    }
}

// ── State change parsing ────────────────────────────────────────────

fn try_parse_state_change(trimmed: &str, current_time: i64) -> Option<TimingStateChange> {
    // Pattern: ALIAS is STATE
    let is_pos = trimmed.find(" is ")?;
    let participant = trimmed[..is_pos].trim().to_string();
    let state = trimmed[is_pos + 4..].trim().to_string();

    // Sanity: participant name should not contain special chars that indicate
    // this line is something else (time marker, message, constraint)
    if participant.contains('@')
        || participant.contains('<')
        || participant.contains('>')
        || participant.starts_with('"')
    {
        return None;
    }

    Some(TimingStateChange {
        participant,
        time: current_time,
        state,
    })
}

// ── Message parsing ─────────────────────────────────────────────────

fn try_parse_message(trimmed: &str, current_time: i64) -> Option<TimingMessage> {
    // Pattern: FROM -> TO : label
    // Pattern: FROM -> TO@+OFFSET : label
    // Pattern: FROM <- TO : label

    // Check for constraint first (<->)
    if trimmed.contains("<->") {
        return None;
    }

    let arrow_pos = trimmed.find(" -> ").or_else(|| trimmed.find(" <- "))?;
    let is_left_arrow = trimmed[arrow_pos..].starts_with(" <- ");

    let left = trimmed[..arrow_pos].trim();
    let right_and_label = trimmed[arrow_pos + 4..].trim();

    // Split right side by " : " to get target and label
    let (right, label) = if let Some(colon_pos) = right_and_label.find(" : ") {
        (
            right_and_label[..colon_pos].trim(),
            right_and_label[colon_pos + 3..].trim().to_string(),
        )
    } else {
        (right_and_label, String::new())
    };

    // Parse target: might have @+OFFSET (e.g., DNS@+50)
    let (target, target_offset) = if let Some(at_pos) = right.find('@') {
        let name = &right[..at_pos];
        let offset_str = &right[at_pos + 1..];
        if let Some(after_plus) = offset_str.strip_prefix('+') {
            let val = after_plus.parse::<i64>().unwrap_or(0);
            (name.to_string(), val)
        } else if let Ok(val) = offset_str.parse::<i64>() {
            // absolute time on target
            (name.to_string(), val - current_time)
        } else {
            (right.to_string(), 0)
        }
    } else {
        (right.to_string(), 0)
    };

    let (from, to, from_time, to_time) = if is_left_arrow {
        (
            target.clone(),
            left.to_string(),
            current_time + target_offset,
            current_time,
        )
    } else {
        (
            left.to_string(),
            target,
            current_time,
            current_time + target_offset,
        )
    };

    Some(TimingMessage {
        from,
        to,
        label,
        from_time,
        to_time,
    })
}

// ── Constraint parsing ──────────────────────────────────────────────

fn try_parse_constraint(
    trimmed: &str,
    participant_context: &Option<String>,
) -> Option<TimingConstraint> {
    // Pattern: @TIME1 <-> @+TIME2 : label
    // Must be within a participant context (@ALIAS block)
    if !trimmed.contains("<->") {
        return None;
    }
    let participant = participant_context.as_ref()?.clone();

    let arrow_pos = trimmed.find("<->")?;
    let left = trimmed[..arrow_pos].trim();
    let right_and_label = trimmed[arrow_pos + 3..].trim();

    // Split by " : " to get right time and label
    let (right, label) = if let Some(colon_pos) = right_and_label.find(" : ") {
        (
            right_and_label[..colon_pos].trim(),
            right_and_label[colon_pos + 3..].trim().to_string(),
        )
    } else {
        (right_and_label, String::new())
    };

    // Parse left time: @NUMBER or @+OFFSET
    let start_time = parse_time_ref(left)?;

    // Parse right time: @NUMBER or @+OFFSET (relative to start_time for constraints)
    let end_time = parse_constraint_end_time(right, start_time)?;

    Some(TimingConstraint {
        participant,
        start_time,
        end_time,
        label,
    })
}

/// Parse a time reference like @100 or @+50
fn parse_time_ref(s: &str) -> Option<i64> {
    let s = s.trim();
    if !s.starts_with('@') {
        return None;
    }
    let rest = &s[1..];
    if let Some(after_plus) = rest.strip_prefix('+') {
        after_plus.parse::<i64>().ok()
    } else {
        rest.parse::<i64>().ok()
    }
}

/// Parse the end time reference in a constraint.
/// @+OFFSET means relative to start_time, @NUMBER means absolute.
fn parse_constraint_end_time(s: &str, start_time: i64) -> Option<i64> {
    let s = s.trim();
    if !s.starts_with('@') {
        return None;
    }
    let rest = &s[1..];
    if let Some(after_plus) = rest.strip_prefix('+') {
        let offset = after_plus.parse::<i64>().ok()?;
        Some(start_time + offset)
    } else {
        rest.parse::<i64>().ok()
    }
}

// ── Note parsing ────────────────────────────────────────────────────

enum TimingNoteParseResult {
    SingleLine(TimingNote),
    MultiLineStart {
        position: String,
        target: Option<String>,
    },
}

/// Parse a timing diagram note line.
///
/// Supported forms:
///   `note on Participant : text`       (single-line, attached to participant)
///   `note on Participant`              (multi-line start)
///   `note top of Participant : text`   (single-line with position)
///   `note bottom of Participant`       (multi-line start with position)
fn try_parse_timing_note(line: &str) -> Option<TimingNoteParseResult> {
    let trimmed = line.trim();
    if !trimmed.starts_with("note ") {
        return None;
    }

    let rest = trimmed[5..].trim();

    // `note on Participant : text` or `note on Participant`
    if let Some(after_on) = rest.strip_prefix("on ") {
        let after_on = after_on.trim();

        if let Some(colon_pos) = after_on.find(':') {
            let target = after_on[..colon_pos].trim().to_string();
            let text = after_on[colon_pos + 1..]
                .trim()
                .replace("\\n", "\n")
                .replace(super::NEWLINE_CHAR, "\n");
            return Some(TimingNoteParseResult::SingleLine(TimingNote {
                text,
                position: "top".to_string(),
                target: Some(target),
            }));
        }

        let target = after_on.trim().to_string();
        return Some(TimingNoteParseResult::MultiLineStart {
            position: "top".to_string(),
            target: if target.is_empty() {
                None
            } else {
                Some(target)
            },
        });
    }

    // `note top/bottom/left/right of Participant : text`
    for pos in &["top", "bottom", "left", "right"] {
        if !rest.starts_with(pos) {
            continue;
        }
        let after_pos = rest[pos.len()..].trim();

        if let Some(after_of) = after_pos.strip_prefix("of ") {
            let after_of = after_of.trim();

            if let Some(colon_pos) = after_of.find(':') {
                let target = after_of[..colon_pos].trim().to_string();
                let text = after_of[colon_pos + 1..]
                    .trim()
                    .replace("\\n", "\n")
                    .replace(super::NEWLINE_CHAR, "\n");
                return Some(TimingNoteParseResult::SingleLine(TimingNote {
                    text,
                    position: pos.to_string(),
                    target: Some(target),
                }));
            }

            let target = after_of.trim().to_string();
            return Some(TimingNoteParseResult::MultiLineStart {
                position: pos.to_string(),
                target: if target.is_empty() {
                    None
                } else {
                    Some(target)
                },
            });
        }
    }

    None
}

// ── Tests ───────────────────────────────────────────────────────────
