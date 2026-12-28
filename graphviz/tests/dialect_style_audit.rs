//! T-151 guard: dialect scene/plugin modules must consume style tokens
//! instead of hard-coding colors.  `src/dialect/style.rs` is the single token
//! owner and is intentionally excluded; the other production sections are
//! scanned before `#[cfg(test)]`.

use std::fs;
use std::path::PathBuf;

fn production_source(path: &std::path::Path) -> String {
    let text = fs::read_to_string(path).expect("read dialect source");
    match text.find("#[cfg(test)]") {
        Some(index) => text[..index].to_string(),
        None => text,
    }
}

fn collect_rust_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dialect dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn dialect_scene_modules_do_not_hardcode_colors() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dialect_dir = root.join("src/dialect");
    let mut files = Vec::new();
    collect_rust_files(&dialect_dir, &mut files);
    files.sort();
    let style_file = dialect_dir.join("style.rs");
    for file in files {
        if file == style_file {
            continue;
        }
        let source = production_source(&file);
        let relative = file.strip_prefix(&root).unwrap_or(&file).display();
        for (line_number, line) in source.lines().enumerate() {
            let trimmed = line.trim();
            if let Some(hash) = trimmed.find('#') {
                let rest = &trimmed[hash + 1..];
                let digits: String = rest
                    .chars()
                    .take_while(|ch| ch.is_ascii_hexdigit())
                    .collect();
                assert!(
                    digits.len() < 3,
                    "{relative}:{} hard-codes color #{digits} outside the style resolver",
                    line_number + 1
                );
            }
        }
    }
}
