//! textspan LUT 移植的 C 对拍测试(graphviz 16.1.0 `lib/common/textspan*.c`)。
use graphviz::common::textspan::{
    Font, LINESPACING, POSTSCRIPT_ALIAS, estimate_text_width_1pt, textspan_size,
    translate_postscript_fontname,
};
use graphviz::common::textspan_lut::ALL_FONT_METRICS;
fn table_checksum() -> (u64, usize, usize) {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut h = OFFSET;
    let mut families = 0usize;
    let mut names = 0usize;
    for f in ALL_FONT_METRICS {
        families += 1;
        for name in f.font_name {
            names += 1;
            for &b in name.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(PRIME);
            }
            h ^= 0xff;
            h = h.wrapping_mul(PRIME);
        }
        let units_per_em = f.units_per_em as u64;
        for k in 0..8 {
            h ^= (units_per_em >> (8 * k)) & 0xff;
            h = h.wrapping_mul(PRIME);
        }
        for (variant, arr) in [
            &f.widths_regular,
            &f.widths_bold,
            &f.widths_italic,
            &f.widths_bold_italic,
        ]
        .into_iter()
        .enumerate()
        {
            // The stored slices are trimmed views of C's 128-entry width
            // tables; reconstruct the logical table with -1 outside the range.
            let base = usize::from(f.width_base[variant]);
            for i in 0..128usize {
                let w = if i >= base && i - base < arr.len() {
                    arr[i - base]
                } else {
                    -1i16
                };
                let v = w as u16;
                h ^= u64::from(v & 0xff);
                h = h.wrapping_mul(PRIME);
                h ^= u64::from(v >> 8);
                h = h.wrapping_mul(PRIME);
            }
        }
    }
    (h, families, names)
}
const C_TABLE_CHECKSUM: u64 = 0xeaeba08c_0596155e;
const C_FAMILY_ENTRIES: usize = 11;
const C_FAMILY_NAMES: usize = 40;
#[test]
fn table_transcription_matches_c_checksum() {
    let (hash, families, names) = table_checksum();
    assert_eq!(families, C_FAMILY_ENTRIES, "族条目数与 C 不一致");
    assert_eq!(names, C_FAMILY_NAMES, "族名总数与 C 不一致");
    assert_eq!(
        hash, C_TABLE_CHECKSUM,
        "全表校验和与 C 不一致:表格数据转录有误(#{hash:016x})"
    );
}
const GOLDEN: &[(&str, bool, bool, &str, f64)] = &[
    ("Helvetica", false, false, "hello", 2.11279296875),
    ("Times-Roman", false, false, "hello", 1.99951171875),
    ("FooBar", false, false, "hello", 1.99951171875),
    ("helvetica-bold", false, false, "hello", 1.99951171875),
    ("ARIAL", true, true, "Hello World", 5.55517578125),
    (
        "timesnewroman",
        true,
        false,
        "Graphviz 16.1.0",
        6.8056640625,
    ),
    ("Nunito", false, false, "graphviz", 3.835),
    ("Nunito", true, false, "graphviz", 3.984),
    ("OpenSans", false, true, "Hello, World!", 5.63916015625),
    ("consolas", true, true, "mono spaced", 6.0478515625),
    ("TrebuchetMS", false, false, "abc", 1.57763671875),
    ("Trebuchet_MS", false, false, "abc", 1.57763671875),
    ("TREBUCHET.ms", false, false, "abc", 1.57763671875),
    ("Trebuchet", false, false, "abc", 1.57763671875),
    ("Verdana", true, false, "Wide", 2.83349609375),
    ("Georgia", false, true, "serif italic", 4.48486328125),
    ("Calibri", true, true, "Hello", 2.140625),
    ("dejavusans", false, false, "DejaVu", 3.59375),
    ("nimbusroman", false, false, "N", 0.72216796875),
    ("Helvetica", false, false, "", 0.0),
    ("Helvetica", false, false, " ", 0.27783203125),
    ("Helvetica", false, false, "\x7f", 0.0),
    ("Helvetica", false, false, "\x01\x02", 0.0),
    ("Nunito", false, false, "a\rb", 1.371),
    ("Calibri", true, false, "\x0b\x0c", 0.0),
    ("Helvetica", false, false, "é", 0.5556640625),
    ("Helvetica", false, false, "中文", 1.6669921875),
    ("Helvetica", false, false, "a\0bc", 0.55615234375),
    (
        "Times",
        false,
        false,
        " !\"#$%&'()*+,-./0123456789:;<=>?@A",
        15.95751953125,
    ),
    (
        "Helvetica",
        true,
        false,
        "MNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnop",
        21.02880859375,
    ),
    ("Helvetica", false, true, "qrstuvwxyz{|}~", 6.45703125),
    ("Helvetica", true, true, "hello", 2.33349609375),
    ("Courier", false, false, "monospace 1229", 8.4013671875),
];
#[test]
fn golden_widths_match_c() {
    for (fontname, bold, italic, text, expected) in GOLDEN {
        let got = estimate_text_width_1pt(fontname, text, *bold, *italic);
        assert_eq!(
            got.to_bits(),
            expected.to_bits(),
            "width({fontname:?}, {text:?}, bold={bold}, italic={italic}): got {got}, want {expected}"
        );
    }
}
#[test]
fn linespacing_matches_const_h() {
    assert_eq!(LINESPACING.to_bits(), 1.20f64.to_bits());
}
#[test]
fn textspan_size_matches_c_estimator() {
    let font = Font {
        name: "Helvetica".to_string(),
        size: 14.0,
        flags: 0,
    };
    let span = textspan_size("hello", &font);
    assert_eq!(span.size.0.to_bits(), (14.0 * 2.11279296875f64).to_bits());
    assert_eq!(span.size.1.to_bits(), (14.0 * LINESPACING).to_bits());
    assert_eq!(span.yoffset_layout.to_bits(), 14.0f64.to_bits());
    assert_eq!(span.yoffset_centerline.to_bits(), (0.1 * 14.0f64).to_bits());
    let bold_italic = Font {
        name: "Helvetica".to_string(),
        size: 10.0,
        flags: graphviz::common::textspan::HTML_BF | graphviz::common::textspan::HTML_IF,
    };
    let span_bi = textspan_size("hello", &bold_italic);
    let w_bi = estimate_text_width_1pt("Helvetica", "hello", true, true);
    assert_eq!(span_bi.size.0.to_bits(), (10.0f64 * w_bi).to_bits());
    assert_eq!(
        span_bi.size.0.to_bits(),
        (10.0f64 * 2.33349609375f64).to_bits(),
        "Helvetica bold-italic 'hello' 应取 widths_bold_italic"
    );
    let unknown = Font {
        name: "No Such Font".to_string(),
        size: 14.0,
        flags: 0,
    };
    let span_u = textspan_size("hello", &unknown);
    assert_eq!(span_u.size.0.to_bits(), (14.0 * 1.99951171875f64).to_bits());
}
#[test]
fn postscript_alias_lookup_is_case_insensitive() {
    let ci_cmp = |a: &str, b: &str| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
    for pair in POSTSCRIPT_ALIAS.windows(2) {
        assert_eq!(
            ci_cmp(pair[0].name, pair[1].name),
            std::cmp::Ordering::Less,
            "{} 应排在 {} 之前",
            pair[0].name,
            pair[1].name
        );
    }
    let times = translate_postscript_fontname("Times-Roman").expect("Times-Roman 应在别名表中");
    assert_eq!(times.family, "Times");
    assert_eq!(
        translate_postscript_fontname("tIMeS-rOmAn")
            .expect("大小写不敏感")
            .name,
        "Times-Roman"
    );
    let narrow =
        translate_postscript_fontname("Helvetica-Narrow-BoldOblique").expect("应命中长名条目");
    assert_eq!(narrow.weight, Some("bold"));
    assert_eq!(narrow.stretch, Some("condensed"));
    assert_eq!(narrow.style, Some("oblique"));
    assert_eq!(narrow.xfig_code, 23);
    assert!(translate_postscript_fontname("No Such Font").is_none());
}
fn harness_binary() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("TSPAN_HARNESS") {
        let path = std::path::PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../cross-validate/c_harness/tspan");
    if path.is_file() {
        return Some(path);
    }
    None
}
struct XorShift(u64);
impl XorShift {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}
const RANDOM_POOL: &[char] = &[
    'a', 'b', 'z', 'A', 'Z', 'M', 'q', '0', '9', '4', ' ', '!', '"', '#', '%', '&', '\'', '(', ')',
    '*', '+', ',', '-', '.', '/', ':', ';', '<', '=', '>', '?', '@', '[', '\\', ']', '^', '_', '`',
    '{', '|', '}', '~', 'é', '中', '\u{7f}', '\u{1}', '\u{b}',
];
#[test]
fn widths_match_c_harness_on_random_texts() {
    let Some(harness) = harness_binary() else {
        eprintln!(
            "SKIP: C reference harness not found.\n  \
             build it (see cross-validate/c_harness/tspan_harness.c) and point\n  \
             TSPAN_HARNESS at the binary to enable this comparison."
        );
        return;
    };
    let mut rng = XorShift(0x2026_0922_1234_5678);
    let mut cases: Vec<(String, bool, bool, String)> = Vec::new();
    for family in ALL_FONT_METRICS {
        for name in family.font_name {
            for &(bold, italic) in &[(false, false), (true, false), (false, true), (true, true)] {
                for _ in 0..12 {
                    let len = rng.below(25);
                    let text: String = (0..len)
                        .map(|_| RANDOM_POOL[rng.below(RANDOM_POOL.len())])
                        .collect();
                    cases.push(((*name).to_string(), bold, italic, text));
                }
            }
        }
    }
    assert!(cases.len() >= 40 * 4 * 12);
    let mut stdin = Vec::new();
    for (name, bold, italic, text) in &cases {
        let c_name = if name.contains(' ') {
            name.replace(' ', "_")
        } else {
            name.clone()
        };
        stdin.extend_from_slice(
            format!(
                "{c_name} {} {} {text}\n",
                u8::from(*bold),
                u8::from(*italic)
            )
            .as_bytes(),
        );
    }
    use std::io::Write as _;
    let mut child = std::process::Command::new(harness)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("无法运行 C harness");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&stdin)
        .expect("写入 harness stdin");
    let out = child.wait_with_output().expect("读取 harness stdout");
    assert!(out.status.success(), "harness 退出码非 0");
    let lines = String::from_utf8_lossy(&out.stdout);
    let values: Vec<&str> = lines.lines().collect();
    assert_eq!(values.len(), cases.len(), "harness 输出行数与输入不一致");
    let mut mismatches = 0;
    for ((name, bold, italic, text), c_out) in cases.iter().zip(&values) {
        let c_width: f64 = c_out
            .parse()
            .unwrap_or_else(|e| panic!("无法解析 harness 输出 {c_out:?}: {e}"));
        let rust_width = estimate_text_width_1pt(name, text, *bold, *italic);
        if c_width.to_bits() != rust_width.to_bits() {
            mismatches += 1;
            eprintln!(
                "MISMATCH width({name:?}, {text:?}, bold={bold}, italic={italic}): \
                 rust={rust_width:?} c={c_out}"
            );
        }
    }
    assert_eq!(mismatches, 0, "{mismatches} 个宽度与 C oracle 不一致");
}
