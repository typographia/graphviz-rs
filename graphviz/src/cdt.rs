//! Deterministic dictionary ported from libcdt (Graphviz 16.1.0).
pub const DT_PRIME: u32 = 17109811;
const HSLOT: usize = 256;
pub fn dtstrhash(s: &[u8]) -> u32 {
    let mut h: u32 = 0;
    let mut i: usize = 0;
    while i < s.len() && s[i] != 0 {
        let next = if i + 1 < s.len() { s[i + 1] } else { 0 };
        h = h
            .wrapping_add(((s[i] as u32) << 8) + next as u32)
            .wrapping_mul(DT_PRIME);
        i += if next != 0 { 2 } else { 1 };
    }
    h.wrapping_add(i as u32).wrapping_mul(DT_PRIME)
}
#[derive(Clone)]
struct Slot<T> {
    hash: u32,
    key: Box<str>,
    value: T,
}
#[derive(Clone)]
pub struct Dict<T> {
    buckets: Vec<Vec<Slot<T>>>,
    len: usize,
}
impl<T> Dict<T> {
    pub fn new() -> Self {
        Dict {
            buckets: Vec::new(),
            len: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    fn bucket_of(&self, hash: u32) -> Option<usize> {
        if self.buckets.is_empty() {
            None
        } else {
            Some((hash & (self.buckets.len() as u32 - 1)) as usize)
        }
    }
    fn find_slot(&self, hash: u32, key: &str) -> Option<(usize, usize)> {
        let bucket = self.bucket_of(hash)?;
        self.buckets[bucket]
            .iter()
            .position(|slot| slot.hash == hash && slot.key.as_ref() == key)
            .map(|pos| (bucket, pos))
    }
    fn grow(&mut self) {
        let old_n = self.buckets.len();
        let mut n = if old_n == 0 { HSLOT } else { old_n };
        while self.len > 2 * n {
            n <<= 1;
        }
        if n == old_n {
            return;
        }
        self.buckets.resize_with(n, Vec::new);
        for i in 0..old_n {
            let mut j = 0;
            while j < self.buckets[i].len() {
                let dest = (self.buckets[i][j].hash & (n as u32 - 1)) as usize;
                if dest == i {
                    j += 1;
                } else {
                    let slot = self.buckets[i].remove(j);
                    self.buckets[dest].insert(0, slot);
                }
            }
        }
    }
    pub fn insert(&mut self, key: &str, value: T) -> Option<T> {
        let hash = dtstrhash(key.as_bytes());
        if let Some((bucket, pos)) = self.find_slot(hash, key) {
            let old = std::mem::replace(&mut self.buckets[bucket][pos].value, value);
            return Some(old);
        }
        self.len += 1;
        if self.len > 2 * self.buckets.len() {
            self.grow();
        }
        let bucket = self.bucket_of(hash).expect("table allocated by grow");
        self.buckets[bucket].insert(
            0,
            Slot {
                hash,
                key: key.into(),
                value,
            },
        );
        None
    }
    pub fn get_mtf(&mut self, key: &str) -> Option<&mut T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        if pos > 0 {
            let slot = self.buckets[bucket].remove(pos);
            self.buckets[bucket].insert(0, slot);
        }
        Some(&mut self.buckets[bucket][0].value)
    }
    pub fn get(&self, key: &str) -> Option<&T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        Some(&self.buckets[bucket][pos].value)
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        let slot = self.buckets[bucket].remove(pos);
        self.len -= 1;
        Some(slot.value)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.buckets
            .iter()
            .flatten()
            .map(|slot| (slot.key.as_ref(), &slot.value))
    }
    /// Rebuild a dictionary whose iteration order matches `entries` exactly.
    /// Entries are in the flattened bucket order observed from a source dict.
    pub fn from_ordered(entries: impl IntoIterator<Item = (String, T)>) -> Dict<T> {
        let entries: Vec<(String, T)> = entries.into_iter().collect();
        let mut n = HSLOT;
        while entries.len() > 2 * n {
            n <<= 1;
        }
        let mut buckets: Vec<Vec<Slot<T>>> = (0..n).map(|_| Vec::new()).collect();
        for (key, value) in entries {
            let hash = dtstrhash(key.as_bytes());
            let bucket = (hash & (n as u32 - 1)) as usize;
            buckets[bucket].push(Slot {
                hash,
                key: key.into_boxed_str(),
                value,
            });
        }
        let len = buckets.iter().map(Vec::len).sum();
        Dict { buckets, len }
    }
}
impl<T> Default for Dict<T> {
    fn default() -> Self {
        Dict::new()
    }
}
