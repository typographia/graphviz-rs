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

pub mod cluster;
pub mod ellipse;
pub mod fxhash;
pub mod taper;
pub mod usershape;
pub mod epsf;
pub mod math;
pub mod glibc_qsort;
pub mod postproc;
pub mod rng;
pub mod shape;
pub mod selfarc;
pub mod spline;
pub mod strconv;
pub mod textspan;
pub mod textspan_lut;
pub mod label_index;
pub mod xlabel;

/// C `mapBool(p, false)` (utils.c:325-339) — the exact default-false
/// reader, shared by every engine (the once-rule; the pre-W2 copies carried
/// two defects this transcription fixes: the word arms are strcasecmp —
/// case-INSENSITIVE — and the digit arm is `(int)strtol(p, NULL, 10) != 0`,
/// so `4294967296` wraps to 0 and reads FALSE, probe-verified against the
/// reference).  The fall-through (non-empty, non-word, not digit-led)
/// returns the DEFAULT, never atoi.
pub fn map_bool(p: &str) -> bool {
    if p.is_empty() {
        return false;
    }
    if p.eq_ignore_ascii_case("false") || p.eq_ignore_ascii_case("no") {
        return false;
    }
    if p.eq_ignore_ascii_case("true") || p.eq_ignore_ascii_case("yes") {
        return true;
    }
    let b = p.as_bytes();
    if b[0].is_ascii_digit() {
        return match strconv::c_strtol(p) {
            Some(v) => (v as i32) != 0, // (int)strtol's truncation
            None => false,
        };
    }
    false
}

/// Writes one of C's `agwarningf` diagnostics to stderr, byte-projected like
/// `cgraph::write`'s `put` (the model text is Latin-1).  Moved verbatim from
/// `rich::mod` at T1.5: its callers (`common::shape`'s port warnings, the nop
/// engine, `rich`'s unknown-shape notice) are no longer all above `rich`.
///
/// T8 (DEV-005): the text is printed **verbatim** — `agerr`'s printer adds
/// only the `Warning: ` prefix (agerror.c:86-125), no newline; the caller's
/// text carries C's exact trailing bytes, so a `doInt`-style message whose
/// format has no `\n` glues onto the next message exactly as C's does.
pub(crate) fn warn_stderr(text: &str) {
    prefixed_stderr(b"Warning: ", text);
}

/// C `agerrorf` (agerror.c:86-125): `Error: ` + the text, printed
/// immediately, nothing appended.
pub(crate) fn err_stderr(text: &str) {
    prefixed_stderr(b"Error: ", text);
}

/// C `agerr(AGPREV, …)` (agerror.c:111-113): the continuation text with no
/// prefix at all — the bytes continue the previous message's line.
pub(crate) fn prev_stderr(text: &str) {
    raw_stderr(text);
}

fn prefixed_stderr(prefix: &[u8], text: &str) {
    use std::io::Write as _;
    let mut buf = Vec::with_capacity(prefix.len() + text.len());
    buf.extend_from_slice(prefix);
    buf.extend_from_slice(&shape::text::project_latin1(text));
    let _ = std::io::stderr().write_all(&buf);
}

pub(crate) fn raw_stderr(text: &str) {
    use std::io::Write as _;
    let _ = std::io::stderr().write_all(&shape::text::project_latin1(text));
}

/// C's `UNREACHABLE()` (util/unreachable.h:30-35): `file:line: claimed
/// unreachable code was reached` on stderr, then `abort()`.  The process
/// must die by SIGABRT (exit status 134) like the reference, so the port
/// cannot use a Rust panic here (that exits 101).  `file`/`line` are the
/// C source position, never the port's.
pub(crate) fn c_unreachable(file: &str, line: u32) -> ! {
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    let _ = writeln!(std::io::stderr(), "{file}:{line}: claimed unreachable code was reached");
    std::process::abort()
}

/// glibc's `assert()` failure (ortho.c:389-390 and friends):
/// `<prog>: file:line: func: Assertion <expr> failed.` then `abort()`.
/// `<prog>` is `program_invocation_short_name` — the basename of argv[0].
pub(crate) fn c_assert_fail(file: &str, line: u32, func: &str, expr: &str) -> ! {
    use std::io::Write as _;
    let prog = std::env::args_os()
        .next()
        .map(|a| {
            std::path::Path::new(&a)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| "dot".to_string())
        })
        .unwrap_or_else(|| "dot".to_string());
    let _ = std::io::stdout().flush();
    let _ = writeln!(
        std::io::stderr(),
        "{prog}: {file}:{line}: {func}: Assertion `{expr}' failed."
    );
    std::process::abort()
}

/// The render-side slice of C's `agmaxerr` (agerror.c:140-141): the emit
/// path prints its ERROR-class diagnostics immediately (like C's `agerr`)
/// and has no `Diagnostics` sink in reach, so the level rides this flag to
/// the CLI's per-graph exit fold (`agreseterrors`, cmd/dot/dot.c:74).
pub fn bump_max_error() {
    RENDER_ERROR.with(|e| e.set(true));
}

/// `agreseterrors` for [`bump_max_error`]: read and clear.
pub fn take_max_error() -> bool {
    RENDER_ERROR.with(|e| e.replace(false))
}

thread_local! {
    static RENDER_ERROR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// C `emit_once` (emit.c:3731-3744): true on the first call per key, false
/// after — the once-per-process guard behind the renderer warnings (the
/// unknown-color notice, `parseSegs`' two messages).  C keys a `Dtoset`; a
/// sorted set reproduces the membership test, and this is not an output path.
/// The per-graph slice of the once-machinery: C's htmlEntityUTF8 notices
/// clear their flag when the graph object changes (utils.c:1190-1194,
/// `lastg != g`), so each new graph observes them once.  The CLI calls
/// [`begin_graph_epoch`] per parsed graph; the wasm binding parses one graph
/// per call, which is the same cadence.
pub(crate) fn begin_graph_epoch() {
    GRAPH_ONCE.with(|seen| seen.borrow_mut().clear());
}

/// [`once`] keyed per graph epoch (see [`begin_graph_epoch`]).
pub(crate) fn graph_once(key: &str) -> bool {
    GRAPH_ONCE.with(|seen| seen.borrow_mut().insert(key.to_string()))
}

thread_local! {
    static GRAPH_ONCE: std::cell::RefCell<std::collections::BTreeSet<String>> =
        const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
}

pub(crate) fn once(key: &str) -> bool {
    use std::cell::RefCell;
    thread_local! {
        static SEEN: RefCell<std::collections::BTreeSet<String>> =
            const { RefCell::new(std::collections::BTreeSet::new()) };
    }
    SEEN.with(|seen| seen.borrow_mut().insert(key.to_string()))
}
