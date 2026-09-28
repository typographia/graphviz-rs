//! Engine-reachable shared code.  M0 held only the textspan estimator; the
//! M1 T1.5 relocation (design §4/§5) adds the shape/port/label-measure stack
//! ([`shape`], with `text`/`html`/`bezier` inside it), the xlabel solver
//! ([`xlabel`], the RULEBOOK §10.3 single copy) and C's float-parse prefixes
//! ([`strconv`]) — everything a layout engine needs that is not the model, so
//! the engines depend downward only and `rich` consumes the same stack for
//! emit instead of duplicating it (the once-rule, RULEBOOK §4).
//!
//! [`crate::common::warn_stderr`] lives here too: the relocated stack and the
//! nop engine print C's `agwarningf` texts through it, and both sit below
//! `rich` in the module DAG.

pub mod shape;
pub mod spline;
pub mod strconv;
pub mod textspan;
pub mod textspan_lut;
pub mod xlabel;

/// Writes one of C's `agwarningf` diagnostics to stderr, byte-projected like
/// `cgraph::write`'s `put` (the model text is Latin-1).  Moved verbatim from
/// `rich::mod` at T1.5: its callers (`common::shape`'s port warnings, the nop
/// engine, `rich`'s unknown-shape notice) are no longer all above `rich`.
pub(crate) fn warn_stderr(text: &str) {
    use std::io::Write as _;
    let mut buf = Vec::with_capacity(text.len() + 9);
    buf.extend_from_slice(b"Warning: ");
    buf.extend_from_slice(&shape::text::project_latin1(text));
    buf.push(b'\n');
    let _ = std::io::stderr().write_all(&buf);
}
