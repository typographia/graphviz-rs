//! Shared slice sorting for size: one compact stable sort per element type
//! with a type-erased comparator, instead of a generic sort body instantiated
//! for every call-site closure.  Short slices use insertion sort with element
//! shifting; longer slices run a bottom-up stable merge alternating between
//! the slice and one scratch copy, moving each element at most once per pass.
use std::cmp::Ordering;

const INSERTION_MAX: usize = 16;

pub fn sort_by<T: Copy>(items: &mut [T], compare: &mut dyn FnMut(&T, &T) -> Ordering) {
    let len = items.len();
    if len < 2 {
        return;
    }
    if len <= INSERTION_MAX {
        insertion_sort(items, compare);
        return;
    }
    let mut scratch = items.to_vec();
    for chunk in scratch.chunks_mut(INSERTION_MAX) {
        insertion_sort(chunk, compare);
    }
    let in_items = {
        let mut src: &mut [T] = &mut scratch;
        let mut dst: &mut [T] = items;
        let mut width = INSERTION_MAX;
        let mut in_items = false;
        while width < len {
            merge_runs(&*src, &mut *dst, width, compare);
            std::mem::swap(&mut src, &mut dst);
            in_items = !in_items;
            width = width.saturating_mul(2);
        }
        in_items
    };
    if !in_items {
        items.copy_from_slice(&scratch);
    }
}

fn insertion_sort<T: Copy>(items: &mut [T], compare: &mut dyn FnMut(&T, &T) -> Ordering) {
    for i in 1..items.len() {
        let value = items[i];
        let mut j = i;
        while j > 0 {
            let prev = &items[j - 1];
            if compare(prev, &value) != Ordering::Greater {
                break;
            }
            items[j] = *prev;
            j -= 1;
        }
        items[j] = value;
    }
}

fn merge_runs<T: Copy>(
    src: &[T],
    dst: &mut [T],
    width: usize,
    compare: &mut dyn FnMut(&T, &T) -> Ordering,
) {
    let len = src.len();
    let mut start = 0usize;
    while start < len {
        let mid = (start + width).min(len);
        let end = (start + 2 * width).min(len);
        if mid == end {
            dst[start..end].copy_from_slice(&src[start..end]);
            start = end;
            continue;
        }
        let left = &src[start..mid];
        let right = &src[mid..end];
        let out = &mut dst[start..end];
        let (mut i, mut j, mut k) = (0usize, 0usize, 0usize);
        while i < left.len() && j < right.len() {
            if compare(&left[i], &right[j]) != Ordering::Greater {
                out[k] = left[i];
                i += 1;
            } else {
                out[k] = right[j];
                j += 1;
            }
            k += 1;
        }
        if i < left.len() {
            out[k..].copy_from_slice(&left[i..]);
        } else if j < right.len() {
            out[k..].copy_from_slice(&right[j..]);
        }
        start = end;
    }
}

pub fn sort<T: Copy + Ord>(items: &mut [T]) {
    sort_by(items, &mut |a, b| a.cmp(b));
}

pub fn sort_by_key<T: Copy, K: Ord>(items: &mut [T], key: &mut dyn FnMut(&T) -> K) {
    sort_by(items, &mut |a, b| key(a).cmp(&key(b)));
}
