//! Engine-reachable shared code.  M0 held only the textspan estimator; the
pub mod cluster;
pub mod datapar;
pub mod ellipse;
pub mod epsf;
pub mod font_tables;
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
pub mod text_metrics;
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
fn filepath_slot() -> &'static std::sync::Mutex<Option<String>> {
    static FILEPATH: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    FILEPATH.get_or_init(|| std::sync::Mutex::new(None))
}
pub(crate) fn set_filepath(path: Option<&str>) {
    let mut slot = filepath_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *slot = path.map(str::to_string);
}
pub(crate) fn filepath() -> Option<String> {
    filepath_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}
pub(crate) fn c_unreachable(file: &str, line: u32) -> ! {
    panic!("{file}:{line}: claimed unreachable code was reached")
}
pub(crate) fn c_assert_fail(file: &str, line: u32, func: &str, expr: &str) -> ! {
    let prog = std::env::args_os()
        .next()
        .map(|a| {
            std::path::Path::new(&a)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| "dot".to_string())
        })
        .unwrap_or_else(|| "dot".to_string());
    panic!("{prog}: {file}:{line}: {func}: Assertion `{expr}' failed.")
}
fn graph_once_slot() -> &'static std::sync::Mutex<crate::common::ordered::OrderedSet<String>> {
    static GRAPH_ONCE: std::sync::OnceLock<
        std::sync::Mutex<crate::common::ordered::OrderedSet<String>>,
    > = std::sync::OnceLock::new();
    GRAPH_ONCE.get_or_init(|| std::sync::Mutex::new(crate::common::ordered::OrderedSet::new()))
}
pub(crate) fn begin_graph_epoch() {
    graph_once_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}
pub(crate) fn graph_once(key: &str) -> bool {
    graph_once_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key.to_string())
}
fn once_slot() -> &'static std::sync::Mutex<crate::common::ordered::OrderedSet<String>> {
    static SEEN: std::sync::OnceLock<std::sync::Mutex<crate::common::ordered::OrderedSet<String>>> =
        std::sync::OnceLock::new();
    SEEN.get_or_init(|| std::sync::Mutex::new(crate::common::ordered::OrderedSet::new()))
}
pub(crate) fn once(key: &str) -> bool {
    once_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key.to_string())
}
