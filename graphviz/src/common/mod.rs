//! Engine-reachable shared code.  M0 held only the textspan estimator; the
pub mod cluster;
pub mod ellipse;
pub mod epsf;
pub mod fxhash;
pub mod glibc_qsort;
pub mod iter;
pub mod label_index;
pub mod math;
pub mod ordered;
pub mod postproc;
pub mod rng;
pub mod selfarc;
pub mod shape;
pub mod sort;
pub mod spline;
pub mod strconv;
pub mod taper;
pub mod textspan;
pub mod textspan_lut;
pub mod usershape;
pub mod xlabel;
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
            Some(v) => (v as i32) != 0,
            None => false,
        };
    }
    false
}
pub(crate) fn warn_stderr(text: &str) {
    prefixed_stderr(b"Warning: ", text);
}
pub(crate) fn err_stderr(text: &str) {
    prefixed_stderr(b"Error: ", text);
}
pub(crate) fn prev_stderr(text: &str) {
    raw_stderr(text);
}
fn stderr_sanitized(text: &str, out: &mut Vec<u8>) {
    for b in shape::text::project_latin1(text) {
        if (b < 0x20 && !matches!(b, b'\t' | b'\n' | 0x0b | 0x0c | b'\r')) || b == 0x7f {
            out.push(b'\\');
            out.push(b'0' + ((b >> 6) & 7));
            out.push(b'0' + ((b >> 3) & 7));
            out.push(b'0' + (b & 7));
        } else {
            out.push(b);
        }
    }
}
fn prefixed_stderr(prefix: &[u8], text: &str) {
    use std::io::Write as _;
    let mut buf = Vec::with_capacity(prefix.len() + text.len());
    buf.extend_from_slice(prefix);
    stderr_sanitized(text, &mut buf);
    let _ = std::io::stderr().write_all(&buf);
}
pub(crate) fn raw_stderr(text: &str) {
    use std::io::Write as _;
    let mut buf = Vec::with_capacity(text.len());
    stderr_sanitized(text, &mut buf);
    let _ = std::io::stderr().write_all(&buf);
}
thread_local! { static FILEPATH: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
pub(crate) fn set_filepath(path: Option<&str>) {
    FILEPATH.with(|p| *p.borrow_mut() = path.map(str::to_string));
}
pub(crate) fn filepath() -> Option<String> {
    FILEPATH.with(|p| p.borrow().clone())
}
pub(crate) fn c_unreachable(file: &str, line: u32) -> ! {
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    let _ = writeln!(
        std::io::stderr(),
        "{file}:{line}: claimed unreachable code was reached"
    );
    std::process::abort()
}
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
pub fn bump_max_error() {
    RENDER_ERROR.with(|e| e.set(true));
}
pub fn take_max_error() -> bool {
    RENDER_ERROR.with(|e| e.replace(false))
}
thread_local! { static RENDER_ERROR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub(crate) fn begin_graph_epoch() {
    GRAPH_ONCE.with(|seen| seen.borrow_mut().clear());
}
pub(crate) fn graph_once(key: &str) -> bool {
    GRAPH_ONCE.with(|seen| seen.borrow_mut().insert(key.to_string()))
}
thread_local! {
static GRAPH_ONCE: std::cell::RefCell<crate::common::ordered::OrderedSet<String>> = const { std::cell::RefCell::new(crate::common::ordered::OrderedSet::new()) }; }
pub(crate) fn once(key: &str) -> bool {
    use std::cell::RefCell;
    thread_local! { static SEEN: RefCell<crate::common::ordered::OrderedSet<String>> = const { RefCell::new(crate::common::ordered::OrderedSet::new()) }; }
    SEEN.with(|seen| seen.borrow_mut().insert(key.to_string()))
}
