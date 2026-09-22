//! Deterministic dictionary ported from libcdt (Graphviz 16.1.0).
//!
//! cgraph keeps every node table, edge table and subgraph table in a cdt
//! `Dtset` dictionary, and its node/edge *processing order* is whatever order
//! `dtfirst`/`dtnext` enumerate the hash buckets in. That order therefore has
//! to be reproduced exactly, bucket layout and chain order included; this
//! module is a structural port of the C code, not a `HashMap` wrapper.
//!
//! Upstream sources (paths relative to the C graphviz checkout):
//! - `lib/cdt/dtstrhash.c` — the string hash
//! - `lib/cdt/dthash.c` — `dthash` (search/insert/delete) and `dthtab` (rehash)
//! - `lib/cdt/dthdr.h` — `HSLOT`/`HRESIZE`/`HLOAD`/`HINDEX` table constants
//! - `lib/cdt/dtopen.c` — a fresh dict starts with zero slots
//!
//! Behaviour pinned against the C reference by `graphviz/tests/cdt_c.rs`,
//! which cross-checks enumeration order with
//! `cross-validate/c_harness/cdt_order.c`.

/// cdt's hash multiplier (`lib/cdt/dtstrhash.c`: `#define DT_PRIME 17109811`).
pub const DT_PRIME: u32 = 17109811;

/// Initial slot count of the hash table (`lib/cdt/dthdr.h`: `#define HSLOT 256`).
const HSLOT: usize = 256;

/// Port of `dtstrhash` (`lib/cdt/dtstrhash`), called by cdt as
/// `dtstrhash(key, disc->size)` with `size < 0` for C-string keys — the only
/// form graphviz uses.
///
/// The C function has two branches:
/// - `n <= 0` (used by graphviz): walk the NUL-terminated string two bytes at
///   a time, `h = (h + (s[0] << 8) + s[1]) * DT_PRIME`; the final byte is
///   stepped over singly, contributing `(s[i] << 8) + 0`; the consumed length
///   is then added: `h = (h + n) * DT_PRIME`.
/// - `n > 0`: same recurrence over an explicit length (one trailing byte when
///   the length is odd).
///
/// For NUL-free input the two branches agree byte for byte, so this port
/// takes the slice, stops at the first NUL (exact `n <= 0` semantics) and
/// returns `(h + consumed_len) * DT_PRIME`. In particular an empty slice
/// hashes to `(0 + 0) * DT_PRIME == 0`.
pub fn dtstrhash(s: &[u8]) -> u32 {
    let mut h: u32 = 0;
    let mut i: usize = 0;
    // C: `for (; *s != 0; s += s[1] ? 2 : 1)`
    while i < s.len() && s[i] != 0 {
        let next = if i + 1 < s.len() { s[i + 1] } else { 0 };
        h = h
            .wrapping_add(((s[i] as u32) << 8) + next as u32)
            .wrapping_mul(DT_PRIME);
        i += if next != 0 { 2 } else { 1 };
    }
    // C: `return (h + (unsigned)n) * DT_PRIME;` with n == consumed length.
    h.wrapping_add(i as u32).wrapping_mul(DT_PRIME)
}

/// One chain element: a `Dtlink_t`/`Dthold_t` pair from `dthash.c` (the hash
/// value is cached in the link, exactly as `r->hash = hsh` does there).
struct Slot<T> {
    hash: u32,
    key: Box<str>,
    value: T,
}

/// cdt `Dtset` dictionary: a `Vec` of hash buckets (`dt->data.htab`, `ntab`
/// slots) where each bucket is the chain of a `Dtlink_t` list in *chain
/// order* (head first, matching the `t->right` traversal).
///
/// Structural invariants mirrored from `dthash.c`:
/// - a fresh dict has no table at all (`dtopen` sets `ntab == 0`); the first
///   insert allocates `HSLOT` (256) slots;
/// - the table doubles when `size > HLOAD(ntab) == 2 * ntab`
///   (`dthash.c: if (++dt->data.size > HLOAD(dt->data.ntab)) dthtab(dt);`);
/// - `dthtab` rehashes **in place**: buckets `[0, old_ntab)` are scanned in
///   order and slots that move are *prepended* to their new chain, so chain
///   order is not simply "insertion order reversed" once a rehash happened;
/// - a new element is prepended to its bucket (`r->right = *s; *s = r;`);
/// - `dtfirst`/`dtnext` walk bucket 0..ntab and, inside a bucket, follow the
///   chain from its head — [`Dict::iter`] reproduces that order.
///
/// # Enumeration-order contract
///
/// [`Dict::iter`] is identical to C's `dtfirst`/`dtnext` order across any
/// sequence of inserts, deletes and iterations. **Interleaved lookups are the
/// exception**: C's `dtsearch`/`dtmatch` move a non-head hit to its bucket's
/// chain front and thereby change the order of everything enumerated
/// afterwards. Callers that look keys up between mutations and then enumerate
/// must route those lookups through [`Dict::get_mtf`]; the non-reordering
/// [`Dict::get`] is only for read paths that do not depend on later
/// enumeration order.
pub struct Dict<T> {
    /// `ntab` bucket heads; index = `hash & (ntab - 1)` (`HINDEX`).
    buckets: Vec<Vec<Slot<T>>>,
    /// `dt->data.size`.
    len: usize,
}

impl<T> Dict<T> {
    /// `dtopen(&disc, Dtset)` for a cgraph-style string discipline.
    pub fn new() -> Self {
        Dict {
            buckets: Vec::new(),
            len: 0,
        }
    }

    /// `dtsize`.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when `dtsize` would be 0.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn bucket_of(&self, hash: u32) -> Option<usize> {
        // dthash.c: `t = dt->data.ntab <= 0 ? NULL : *(s = dt->data.htab + HINDEX(...))`
        if self.buckets.is_empty() {
            None
        } else {
            Some((hash & (self.buckets.len() as u32 - 1)) as usize)
        }
    }

    /// The `dthash.c` search: compare the cached hash first, then the key
    /// (`_DTCMP` with `strcmp` for string keys). Returns the chain position of
    /// the match within its bucket.
    fn find_slot(&self, hash: u32, key: &str) -> Option<(usize, usize)> {
        let bucket = self.bucket_of(hash)?;
        self.buckets[bucket]
            .iter()
            .position(|slot| slot.hash == hash && slot.key.as_ref() == key)
            .map(|pos| (bucket, pos))
    }

    /// `dthtab` (lib/cdt/dthash.c), transliterated so that the chain-order
    /// effects of its in-place rehash are preserved exactly.
    fn grow(&mut self) {
        // /* compute new table size */
        let old_n = self.buckets.len();
        let mut n = if old_n == 0 { HSLOT } else { old_n };
        while self.len > 2 * n {
            // HRESIZE(n) == n << 1, HLOAD(s) == s << 1
            n <<= 1;
        }
        if n == old_n {
            return;
        }

        // /* allocate new table */ — the resized table keeps the contents of
        // the old slots, the fresh ones start out empty.
        self.buckets.resize_with(n, Vec::new);

        // /* rehash elements */: scan the old buckets in order, keep slots
        // whose index is unchanged where they are, prepend the others to
        // their new chain.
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

    /// `dtinsert` on a `Dtset`: if the key is already stored the existing
    /// entry is kept (same slot, same chain position) and its value is
    /// replaced, returning the old value; otherwise the new element is
    /// prepended to its bucket, growing the table first if `dthash.c` would.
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

    /// `dtsearch`/`dtmatch` **with** cdt's move-to-front heuristic: a hit that
    /// is not already its bucket's chain head is unlinked and prepended
    /// (dthash.c, the `DT_MATCH|DT_SEARCH` return path:
    /// `if (p && (dt->data.type & DT_SET) && dt->data.loop <= 0)
    /// { p->right = t->right; t->right = *s; *s = t; }`).
    ///
    /// The reordering is observable in the [`Dict::iter`] order of everything
    /// that comes after it, and cgraph probes its node tables on essentially
    /// every node statement, so callers that interleave lookups with
    /// insert/enumerate must use this and not [`Dict::get`] to stay
    /// byte-compatible with C. Pinned against the C harness by
    /// `iter_order_matches_c_harness_after_dtsearch_probes` in
    /// `graphviz/tests/cdt_c.rs`.
    ///
    /// (`loop <= 0` in C disables the heuristic during a `dtfirst`/`dtnext`
    /// walk; [`Dict::iter`] borrows `&self`, so a walk cannot interleave with
    /// this `&mut self` call and the guard is unobservable here.)
    pub fn get_mtf(&mut self, key: &str) -> Option<&mut T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        if pos > 0 {
            let slot = self.buckets[bucket].remove(pos);
            self.buckets[bucket].insert(0, slot);
        }
        Some(&mut self.buckets[bucket][0].value)
    }

    /// `dtmatch`: look a key up without touching the structure.
    pub fn get(&self, key: &str) -> Option<&T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        Some(&self.buckets[bucket][pos].value)
    }

    /// `dtmatch` as a membership test.
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `dtdelete`: unlink the element from its chain (no rehash — deleting
    /// never resizes the table in cdt).
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let hash = dtstrhash(key.as_bytes());
        let (bucket, pos) = self.find_slot(hash, key)?;
        let slot = self.buckets[bucket].remove(pos);
        self.len -= 1;
        Some(slot.value)
    }

    /// `dtfirst`/`dtnext` enumeration order: buckets in table order, each
    /// chain from its head to its tail.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.buckets
            .iter()
            .flatten()
            .map(|slot| (slot.key.as_ref(), &slot.value))
    }
}

impl<T> Default for Dict<T> {
    fn default() -> Self {
        Dict::new()
    }
}
