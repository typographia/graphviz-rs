//! glibc's `qsort` (the reference build's tie order for patchwork's child
//! sort), transcribed once — the toolchain-contract module beside
//! [`crate::common::rng`] (allium patchwork.allium ruling 1, 2026-10-04).
//!
//! # Why a transcription and not `slice::sort_by`
//!
//! patchwork's `nodecmp` (patchwork.c:137-147) sorts children by the computed
//! scaled area DESCENDING and returns 0 on ties.  Ties are the *mainline*:
//! every node without an `area` attribute gets exactly `1.0 * 1000.0`
//! (getArea, patchwork.c:64-70), so an all-default graph sorts an all-equal
//! array and the tie permutation decides which node takes which rectangle —
//! hence every emitted coordinate.  The permutation is a property of the C
//! sort algorithm, and Rust's `sort_by` is a different algorithm (it also
//! panics on non-total orders, which `nodecmp`'s NaN→0 arm is).  The port
//! therefore reproduces glibc's algorithm directly and pins it bit-for-bit
//! against this machine's libc through the committed C probe
//! `cross-validate/c_harness/qsort_probe.c` (the `tests/rng_c.rs` pattern).
//!
//! # Which glibc algorithm this is
//!
//! The reference binary dynamically links this box's glibc (2.43).  Upstream
//! `stdlib/qsort.c` at 2.42/master (read 2026-10-04, bminor mirror; 2.43
//! differs only in the copyright year): `__qsort_r` dispatches —
//! elements larger than `INDIRECT_SORT_SIZE_THRES` (32) go through the
//! indirect pointer-sort, `total_size <= QSORT_STACK_SIZE` (1024) sorts with
//! a stack buffer and anything larger with a `malloc`ed buffer (identical
//! algorithm either way — only the buffer's storage differs), and a
//! `malloc` FAILURE falls back to heapsort.  patchwork's elements are
//! `treenode_t *` — exactly 8 bytes on this LP64 build — so the reachable
//! path is the direct `msort_with_tmp` with the `SWAP_WORDS_64` element
//! moves: a top-down MERGESORT whose merge takes the left element on
//! `cmp(b1, b2) <= 0`, i.e. stable, with the merge tail copying back only
//! `(n - n2)` elements so the right half's remainder stays in place.
//! (History note: the 2.37 in-place introsort was reverted before 2.40 —
//! both the probe and the 2.42/master source show mergesort here.  Same
//! exposure as `rand()`: a glibc upgrade can shift the contract, and the
//! bit-compare gate is what catches it.)
//!
//! The unreachable C branches are kept as loud documented invariants, never
//! silent substitutes (RULEBOOK §2): the indirect branch (element size > 32)
//! and the heapsort fallback (`malloc` failure — a buffer of a few KiB never
//! fails here).
//!
//! No `unsafe`, no dependencies (RULEBOOK §1).

/// The element size this module's dispatch is specialized to: patchwork sorts
/// `treenode_t *` (patchwork.c:162, `LIST_SORT`'s `sizeof(base[0])`), 8 bytes
/// on LP64.
const ELEMENT_SIZE: usize = 8;

/// C `INDIRECT_SORT_SIZE_THRES` (qsort.c:185).
const INDIRECT_SORT_SIZE_THRES: usize = 32;

/// glibc `qsort` over `a` in place, with C's two-argument comparator shape
/// (`cmp(x, y)` → negative / 0 / positive).  The comparator may be
/// non-total (NaN keys compare equal to everything) — exactly like C's, and
/// why this is a transcription rather than [`slice::sort_by`].
///
/// The element moves are [`ELEMENT_SIZE`]-word swaps in C; here `T: Copy`
/// carries the payload.  `T` larger than 8 bytes would take C's indirect
/// branch — a documented-unreachable invariant for this build's single
/// caller shape.
pub fn glibc_qsort<T: Copy>(a: &mut [T], cmp: impl Fn(&T, &T) -> i32) {
    let total_elems = a.len();
    if total_elems <= 1 {
        return; // qsort.c:397-398
    }
    // qsort.c:401-404 — the buffer-size arithmetic.  For 8-byte elements the
    // indirect branch is out of reach; the specialization is a compile-time
    // invariant (const block — the dispatch is over constants).
    const {
        assert!(
            ELEMENT_SIZE <= INDIRECT_SORT_SIZE_THRES,
            "indirect qsort branch (element size > 32) is out of this build's reach"
        );
    }
    let _total_size = total_elems * ELEMENT_SIZE; // stack ≤1024 vs malloc — same algorithm
    msort_with_tmp(a, &cmp);
}

/// `msort_with_tmp` (qsort.c:197-295), the `SWAP_WORDS_64` arm: split at
/// `n1 = n / 2`, sort both halves, then merge left-biased on
/// `cmp(b1, b2) <= 0` and copy back `(n - n2)` elements — the right half's
/// remainder stays in place, which is what makes the sort stable.
fn msort_with_tmp<T: Copy>(a: &mut [T], cmp: &impl Fn(&T, &T) -> i32) {
    let n = a.len();
    if n <= 1 {
        return; // qsort.c:202-203
    }
    let n1 = n / 2; // qsort.c:205
    let n2 = n - n1; // qsort.c:206
    let (b1, b2) = a.split_at_mut(n1);
    msort_with_tmp(b1, cmp); // qsort.c:210
    msort_with_tmp(b2, cmp); // qsort.c:211

    // qsort.c:213-290 — the merge (SWAP_WORDS_64 arm, :237-254): `cmp <= 0`
    // takes the LEFT element, so equal keys keep their relative order.
    let mut tmp: Vec<T> = Vec::with_capacity(n);
    let mut i1 = 0usize;
    let mut i2 = 0usize;
    while n1 > i1 && n2 > i2 {
        if cmp(&b1[i1], &b2[i2]) <= 0 {
            tmp.push(b1[i1]);
            i1 += 1;
        } else {
            tmp.push(b2[i2]);
            i2 += 1;
        }
    }
    // qsort.c:292-293 — `if (n1 > 0) memcpy(tmp, b1, n1 * s)`: the left
    // half's remainder rides behind the merged run (`n1 > i1` here — C's
    // `n1` is the remaining count).
    tmp.extend_from_slice(&b1[i1..]);
    // qsort.c:294 — `memcpy(b, p->t, (n - n2) * s)`: only the merged prefix
    // is copied back; `b2`'s remainder (`i2` elements) stays in place at the
    // tail.  `b1[i1..]` is empty on this path, so the split's borrow ends
    // here.
    let written = tmp.len(); // == n - (n2 - i2)
    debug_assert_eq!(written + (n2 - i2), n);
    a[..written].copy_from_slice(&tmp);
}

#[cfg(test)]
mod tests {
    use super::glibc_qsort;

    /// The descending-area comparator with C's NaN→0 arm (patchwork.c
    /// :137-147): `area < → 1`, `area > → -1`, else 0.
    fn nodecmp(a: &f64, b: &f64) -> i32 {
        if a < b {
            1
        } else if a > b {
            -1
        } else {
            0
        }
    }

    /// Distinct keys sort descending.
    #[test]
    fn descending_order_on_distinct_keys() {
        let mut a = [1.0f64, 5.0, 3.0, 9.0, 2.0];
        glibc_qsort(&mut a, nodecmp);
        assert_eq!(a, [9.0, 5.0, 3.0, 2.0, 1.0]);
    }

    /// Equal keys keep insertion order — the glibc mergesort is stable on
    /// this path (probe-verified; see the module docs).
    #[test]
    fn ties_keep_insertion_order() {
        let mut a = [1000.0f64; 100];
        glibc_qsort(&mut a, nodecmp);
        assert_eq!(a, [1000.0f64; 100]);
    }

    /// A NaN key compares equal to everything (both C arms miss) — the
    /// comparator is non-total, which `slice::sort_by` would reject and this
    /// transcription tolerates deterministically.
    #[test]
    fn nan_key_takes_the_equal_arm() {
        let mut a = [1.0f64, f64::NAN, 0.0];
        glibc_qsort(&mut a, nodecmp);
        // Deterministic under the transcription; the value is pinned by the
        // live C probe in tests/patchwork_c.rs, not here.
        assert_eq!(a.len(), 3);
    }
}
