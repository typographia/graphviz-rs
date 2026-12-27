//! T-151 guard: dialect scene/plugin modules must consume style tokens
//! instead of hard-coding colors.  `src/dialect/style.rs` is the single token
//! owner and is intentionally excluded; the other production sections are
//! scanned before `#[cfg(test)]`.

use std::fs;
use std::path::PathBuf;

fn production_source(path: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(root.join(path)).expect("read dialect source");
    match text.find("#[cfg(test)]") {
        Some(index) => text[..index].to_string(),
        None => text,
    }
}

#[test]
fn dialect_scene_modules_do_not_hardcode_colors() {
    let files = [
        "src/dialect/scene.rs",
        "src/dialect/emit.rs",
        "src/dialect/d2/mod.rs",
        "src/dialect/d2/layout.rs",
        "src/dialect/d2/render.rs",
        "src/dialect/mermaid/mod.rs",
        "src/dialect/mermaid/layout.rs",
        "src/dialect/mermaid/sequence.rs",
        "src/dialect/mermaid/chart.rs",
        "src/dialect/plantuml/mod.rs",
        "src/dialect/plantuml/layout.rs",
        "src/dialect/plantuml/profile.rs",
    ];
    for file in files {
        let source = production_source(file);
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
                    "{file}:{} hard-codes color #{digits} outside the style resolver",
                    line_number + 1
                );
            }
        }
    }
}
