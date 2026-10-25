//! `psusershape.c` — the EPSF node shape's file half.
//!
//! `epsf_init` (psusershape.c:100-120) sizes a `shape=epsf` node from the
//! file's `%%BoundingBox:` and stores the translate offset and PostScript
//! macro id that `epsf_gencode` (shapes.c:4003-4033) prints.  The contents
//! cache (`EPSF_contents`, psusershape.c:25) is process-global and keyed by
//! the `safefile` result: the first successful parse of a name assigns the
//! macro id, and every later node with that name reuses it (the file is not
//! re-read, so a failure is not cached either).

use crate::cgraph::model::{Graph, NodeId};
use std::cell::{Cell, RefCell};
use std::io::Read;

/// `epsf_t` (types.h:411-415): the gencode's translate offset and macro id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desc {
    pub offset: (f64, f64),
    pub macro_id: i32,
}

/// One `usershape_t` of the cache: the `%%BoundingBox:` ints, the id, and
/// `must_inline` (only the PS writer reads that one).
struct Entry {
    name: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    macro_id: i32,
}

thread_local! {
    static CONTENTS: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static NEXT_MACRO: Cell<i32> = const { Cell::new(0) };
}

/// `desc->offset.x = -us->x - dx / 2` and its y twin (psusershape.c:114-115).
fn desc_of(e: &Entry) -> Desc {
    let (dx, dy) = (e.w as f64, e.h as f64);
    Desc {
        offset: (-(e.x as f64) - dx / 2.0, -(e.y as f64) - dy / 2.0),
        macro_id: e.macro_id,
    }
}

fn cached(name: &str) -> Option<(Desc, (f64, f64))> {
    CONTENTS.with(|v| {
        v.borrow().iter().find(|e| e.name == name).map(|e| {
            (desc_of(e), (e.w as f64, e.h as f64))
        })
    })
}

/// `sscanf(line, "%%%%BoundingBox: %d %d %d %d")` — the C literal's four
/// percents are two scanf `%%` escapes, so the line must START with
/// `%%BoundingBox:`; the four `%d`s then skip whitespace and parse an
/// optional sign and digits, stopping at the first non-digit.
fn bounding_box(line: &[u8]) -> Option<(i32, i32, i32, i32)> {
    const PREFIX: &[u8] = b"%%BoundingBox:";
    if !line.starts_with(PREFIX) {
        return None;
    }
    let mut at = PREFIX.len();
    let mut v = [0i32; 4];
    for slot in &mut v {
        while at < line.len() && line[at].is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        if at < line.len() && (line[at] == b'+' || line[at] == b'-') {
            at += 1;
        }
        let digits = at;
        while at < line.len() && line[at].is_ascii_digit() {
            at += 1;
        }
        if at == digits {
            return None;
        }
        // C's %d overflow is undefined; the reference build wraps, and so
        // does the i64 -> i32 cast
        let text = std::str::from_utf8(&line[start..at]).ok()?;
        *slot = text.parse::<i64>().ok()? as i32;
    }
    Some((v[0], v[1], v[2], v[3]))
}

/// `user_init` (psusershape.c:38-97): the cache hit, else the line scan
/// (`fgets`/`sscanf`) for the bounding box and the `must_inline` marker,
/// then the whole-file read that C needs for the PS inline.  The scan stops
/// at the first line that is both found — the `break` only limits the read
/// window, so a later `%%BoundingBox:` never overrides an earlier one.
fn user_init(name: &str, warnings: &mut Vec<String>) -> Option<(Desc, (f64, f64))> {
    if let Some(hit) = cached(name) {
        return Some(hit);
    }
    let mut fp = match std::fs::File::open(name) {
        Ok(f) => f,
        Err(_) => {
            warnings.push(format!("couldn't open epsf file {name}\n"));
            return None;
        }
    };
    let mut data = Vec::new();
    let read_ok = fp.read_to_end(&mut data).is_ok();
    let mut saw_bb = false;
    let mut must_inline = false;
    let (mut lx, mut ly, mut ux, mut uy) = (0i32, 0i32, 0i32, 0i32);
    for line in data.split(|b| *b == b'\n') {
        if let Some((a, b, c, d)) = bounding_box(line) {
            (lx, ly, ux, uy) = (a, b, c, d);
            saw_bb = true;
        }
        if line.first() != Some(&b'%') && line.windows(4).any(|w| w == b"read") {
            must_inline = true;
        }
        if saw_bb && must_inline {
            break;
        }
    }
    if !saw_bb {
        warnings.push(format!("BoundingBox not found in epsf file {name}\n"));
        return None;
    }
    // `fread(contents, st_size, 1, fp) == 1` — a short read frees the record
    if !read_ok {
        warnings.push(format!("couldn't read from epsf file {name}\n"));
        return None;
    }
    let macro_id = NEXT_MACRO.with(|c| {
        let v = c.get();
        c.set(v + 1);
        v
    });
    let entry = Entry {
        name: name.to_string(),
        x: lx,
        y: ly,
        w: ux - lx,
        h: uy - ly,
        macro_id,
    };
    let out = (desc_of(&entry), (entry.w as f64, entry.h as f64));
    CONTENTS.with(|v| v.borrow_mut().push(entry));
    Some(out)
}

/// `epsf_init` (psusershape.c:100-120): the warnings in raise order, plus
/// the node's `ND_width`/`ND_height` (inches, `PS2INCH`) and the stored
/// `ND_shape_info`.  `size` is `None` on every failure path — C leaves the
/// `width`/`height` attributes in place there.
pub struct Init {
    pub warnings: Vec<String>,
    pub desc: Option<Desc>,
    pub size: Option<(f64, f64)>,
}

pub fn init(g: &Graph, id: NodeId) -> Init {
    let mut warnings = Vec::new();
    let raw = g.node_attr(id, "shapefile").unwrap_or("");
    let Some(path) = crate::common::shape::safefile(g, raw, &mut warnings) else {
        warnings.push(format!(
            "shapefile not set or not found for epsf node {}\n",
            g.node(id).name
        ));
        return Init {
            warnings,
            desc: None,
            size: None,
        };
    };
    match user_init(&path, &mut warnings) {
        Some((desc, (dx, dy))) => Init {
            warnings,
            desc: Some(desc),
            // PS2INCH
            size: Some((dx / 72.0, dy / 72.0)),
        },
        None => Init {
            warnings,
            desc: None,
            size: None,
        },
    }
}

/// `epsf_gencode`'s `ND_shape_info(n)` read for the render side: the same
/// cache lookup, without the init-time warnings (the layout raised them).
/// The size rides along for the engines that re-derive the node box.
pub fn quiet(g: &Graph, id: NodeId) -> Option<(Desc, (f64, f64))> {
    let raw = g.node_attr(id, "shapefile")?;
    if raw.is_empty() {
        return None;
    }
    let path = crate::common::shape::safefile(g, raw, &mut Vec::new())?;
    cached(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounding_box_needs_the_double_percent() {
        assert_eq!(
            bounding_box(b"%%BoundingBox: 10 20 110 220"),
            Some((10, 20, 110, 220))
        );
        assert_eq!(bounding_box(b"%BoundingBox: 10 20 110 220"), None);
        assert_eq!(bounding_box(b" %%BoundingBox: 1 2 3 4"), None);
        assert_eq!(bounding_box(b"%%BoundingBox: 1 2 3"), None);
        assert_eq!(bounding_box(b"%%BoundingBox:1 2 3 4"), Some((1, 2, 3, 4)));
        assert_eq!(bounding_box(b"%%BoundingBox: -1 +2 3 4 trailing"), Some((-1, 2, 3, 4)));
    }
}
