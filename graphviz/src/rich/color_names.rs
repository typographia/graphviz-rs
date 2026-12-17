//! Full named-color table — compact transcription of ALL entries of C
//!
//! `color_names.bin` front-codes the sorted 2,515-name list as
//! `(prefix_len, suffix_len, suffix)` records relative to the previous name;
//! `color_rgba.bin` stores the matching packed RGB[A] quads.  Decoding the
//! names once from these compact tables avoids carrying both a multi-megabyte
//! hex transcription and the B-tree/offset machinery in the wasm image.
pub struct HsvRgbaColor {
    pub name: &'static str,
    pub h: u8,
    pub s: u8,
    pub v: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}
pub const COLOR_COUNT: usize = 2515;
static COLOR_NAMES_DATA: &[u8] = include_bytes!("color_names.bin");
static COLOR_RGBA_DATA: &[u8] = include_bytes!("color_rgba.bin");
struct ColorTables {
    names: Vec<String>,
    known: Vec<String>,
}
static COLOR_TABLES: std::sync::LazyLock<ColorTables> = std::sync::LazyLock::new(|| {
    let data = COLOR_NAMES_DATA;
    let bases_len = u16::from_le_bytes([data[0], data[1]]) as usize;
    let unit_count = u16::from_le_bytes([data[2], data[3]]) as usize;
    let known_count = u16::from_le_bytes([data[4], data[5]]) as usize;
    let other_count = u16::from_le_bytes([data[6], data[7]]) as usize;
    let mut p = 8usize;
    let bases = &data[p..p + bases_len];
    p += bases_len;
    let counts = &data[p..p + unit_count];
    p += unit_count;
    let known = decode_prefix(&data, &mut p, known_count);
    let other = decode_prefix(&data, &mut p, other_count);
    let mut names: Vec<String> = Vec::with_capacity(COLOR_COUNT);
    let mut count_idx = 0usize;
    for base in bases.split(|&b| b == b'|') {
        let count = counts[count_idx] as usize;
        count_idx += 1;
        if base == b"svg" {
            for k in &known {
                let mut s = String::with_capacity(k.len() + 5);
                s.push_str("/svg/");
                s.push_str(k);
                names.push(s);
            }
            continue;
        }
        let base = std::str::from_utf8(base).unwrap_or("");
        for idx in brew_index_order(count) {
            let mut s = String::with_capacity(base.len() + 4);
            s.push('/');
            s.push_str(base);
            s.push('/');
            push_dec(&mut s, *idx);
            names.push(s);
        }
    }
    names.extend(other);
    ColorTables { names, known }
});
fn decode_prefix(data: &[u8], p: &mut usize, count: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(count);
    let mut cur = String::new();
    for _ in 0..count {
        let prefix = data[*p] as usize;
        let len = data[*p + 1] as usize;
        *p += 2;
        cur.truncate(prefix);
        for &b in &data[*p..*p + len] {
            cur.push(b as char);
        }
        *p += len;
        out.push(cur.clone());
    }
    out
}
fn brew_index_order(count: usize) -> &'static [u8] {
    const ORDER: [&[u8]; 13] = [
        &[],
        &[1],
        &[1, 2],
        &[1, 2, 3],
        &[1, 2, 3, 4],
        &[1, 2, 3, 4, 5],
        &[1, 2, 3, 4, 5, 6],
        &[1, 2, 3, 4, 5, 6, 7],
        &[1, 2, 3, 4, 5, 6, 7, 8],
        &[1, 2, 3, 4, 5, 6, 7, 8, 9],
        &[1, 10, 2, 3, 4, 5, 6, 7, 8, 9],
        &[1, 10, 11, 2, 3, 4, 5, 6, 7, 8, 9],
        &[1, 10, 11, 12, 2, 3, 4, 5, 6, 7, 8, 9],
    ];
    ORDER.get(count).copied().unwrap_or(&[])
}
fn push_dec(out: &mut String, n: u8) {
    if n >= 10 {
        out.push((b'0' + n / 10) as char);
        out.push((b'0' + n % 10) as char);
    } else {
        out.push((b'0' + n) as char);
    }
}
pub fn color_name(i: usize) -> &'static str {
    COLOR_TABLES.names[i].as_str()
}
fn cmp_ci(a: &str, b: &str) -> std::cmp::Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let n = ab.len().min(bb.len());
    for i in 0..n {
        let (x, y) = (ab[i].to_ascii_lowercase(), bb[i].to_ascii_lowercase());
        if x != y {
            return x.cmp(&y);
        }
    }
    ab.len().cmp(&bb.len())
}
pub fn svg_known(name: &str) -> bool {
    if name.eq_ignore_ascii_case("transparent") {
        return true;
    }
    let known = &COLOR_TABLES.known;
    let mut lo = 0usize;
    let mut hi = known.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        match cmp_ci(name, &known[mid]) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => lo = mid + 1,
        }
    }
    false
}
pub fn color_rgba(i: usize) -> [u8; 4] {
    let p = i * 3;
    let bit = (COLOR_RGBA_DATA[COLOR_COUNT * 3 + (i >> 3)] >> (i & 7)) & 1;
    [
        COLOR_RGBA_DATA[p],
        COLOR_RGBA_DATA[p + 1],
        COLOR_RGBA_DATA[p + 2],
        if bit != 0 { 0 } else { 255 },
    ]
}
