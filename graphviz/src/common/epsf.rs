//! `psusershape.c` — the EPSF node shape's file half.
use crate::cgraph::model::{Graph, NodeId};
use std::io::Read;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desc {
    pub offset: (f64, f64),
    pub macro_id: i32,
}
#[derive(Clone)]
struct Entry {
    name: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    macro_id: i32,
}
#[derive(Clone, Default)]
struct RegistryInner {
    contents: Vec<Entry>,
    next_macro: i32,
}
pub(crate) struct Registry {
    inner: std::sync::Mutex<RegistryInner>,
}
impl Default for Registry {
    fn default() -> Self {
        Registry {
            inner: std::sync::Mutex::new(RegistryInner::default()),
        }
    }
}
impl Clone for Registry {
    fn clone(&self) -> Self {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Registry {
            inner: std::sync::Mutex::new(inner.clone()),
        }
    }
}
fn desc_of(e: &Entry) -> Desc {
    let (dx, dy) = (e.w as f64, e.h as f64);
    Desc {
        offset: (-(e.x as f64) - dx / 2.0, -(e.y as f64) - dy / 2.0),
        macro_id: e.macro_id,
    }
}
impl Registry {
    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    fn cached(&self, name: &str) -> Option<(Desc, (f64, f64))> {
        self.lock()
            .contents
            .iter()
            .find(|e| e.name == name)
            .map(|e| (desc_of(e), (e.w as f64, e.h as f64)))
    }
}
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
        let text = std::str::from_utf8(&line[start..at]).ok()?;
        *slot = text.parse::<i64>().ok()? as i32;
    }
    Some((v[0], v[1], v[2], v[3]))
}
fn user_init(
    name: &str,
    warnings: &mut Vec<String>,
    registry: &Registry,
) -> Option<(Desc, (f64, f64))> {
    if let Some(hit) = registry.cached(name) {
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
    if !read_ok {
        warnings.push(format!("couldn't read from epsf file {name}\n"));
        return None;
    }
    let mut inner = registry.lock();
    let macro_id = inner.next_macro;
    inner.next_macro += 1;
    let entry = Entry {
        name: name.to_string(),
        x: lx,
        y: ly,
        w: ux - lx,
        h: uy - ly,
        macro_id,
    };
    let out = (desc_of(&entry), (entry.w as f64, entry.h as f64));
    inner.contents.push(entry);
    Some(out)
}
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
            g.node_name(id)
        ));
        return Init {
            warnings,
            desc: None,
            size: None,
        };
    };
    match user_init(&path, &mut warnings, &g.epsf) {
        Some((desc, (dx, dy))) => Init {
            warnings,
            desc: Some(desc),
            size: Some((dx / 72.0, dy / 72.0)),
        },
        None => Init {
            warnings,
            desc: None,
            size: None,
        },
    }
}
pub fn quiet(g: &Graph, id: NodeId) -> Option<(Desc, (f64, f64))> {
    let raw = g.node_attr(id, "shapefile")?;
    if raw.is_empty() {
        return None;
    }
    let path = crate::common::shape::safefile(g, raw, &mut Vec::new())?;
    g.epsf.cached(&path)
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
        assert_eq!(
            bounding_box(b"%%BoundingBox: -1 +2 3 4 trailing"),
            Some((-1, 2, 3, 4))
        );
    }
}
