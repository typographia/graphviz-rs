#![allow(dead_code)]
/// Timing diagram IR
/// Participant type: robust (thick state band) or concise (thin state line)
#[derive(Debug, Clone, PartialEq)]
pub enum TimingParticipantKind {
    Robust,
    Concise,
}

/// A participant (signal/entity) in the timing diagram
#[derive(Debug, Clone)]
pub struct TimingParticipant {
    /// Display name (from quoted string)
    pub name: String,
    /// Alias used in references
    pub alias: Option<String>,
    /// Robust or concise
    pub kind: TimingParticipantKind,
}

impl TimingParticipant {
    /// Return the identifier used for referencing (alias if set, else name)
    pub fn id(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }
}

/// State change: participant enters a new state at a given (absolute) time
#[derive(Debug, Clone)]
pub struct TimingStateChange {
    /// Participant alias/name
    pub participant: String,
    /// Absolute time of the change
    pub time: i64,
    /// New state name
    pub state: String,
}

/// Message arrow between participants
#[derive(Debug, Clone)]
pub struct TimingMessage {
    /// Source participant
    pub from: String,
    /// Target participant
    pub to: String,
    /// Label on the arrow
    pub label: String,
    /// Absolute time at source
    pub from_time: i64,
    /// Absolute time at target (may differ for `TO@+offset` syntax)
    pub to_time: i64,
}

/// Constraint / measurement annotation between two time points on a participant
#[derive(Debug, Clone)]
pub struct TimingConstraint {
    /// Participant this constraint belongs to
    pub participant: String,
    /// Start time (absolute)
    pub start_time: i64,
    /// End time (absolute)
    pub end_time: i64,
    /// Label text
    pub label: String,
}

/// A note annotation on the timing diagram.
#[derive(Debug, Clone)]
pub struct TimingNote {
    pub text: String,
    pub position: String,
    pub target: Option<String>,
}

/// Complete timing diagram intermediate representation.
///
/// All times are stored as resolved absolute values. The parser resolves
/// relative offsets (`@+100`) during parsing so downstream consumers
/// (layout, render) only deal with absolute timestamps.
#[derive(Debug, Clone)]
pub struct TimingDiagram {
    pub participants: Vec<TimingParticipant>,
    pub state_changes: Vec<TimingStateChange>,
    pub messages: Vec<TimingMessage>,
    pub constraints: Vec<TimingConstraint>,
    pub notes: Vec<TimingNote>,
}
