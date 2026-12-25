//! Deterministic data-parallel helpers (T-140).
//!
//! [`par_map_exact`] maps a pure, reentrant function over a slice and returns
//! the results in input order.  The decomposition into work chunks depends
//! only on the item count, never on the thread count, and every item writes
//! its own output slot; there is no cross-item reduction.  Consequently a
//! given input always yields the same bytes regardless of how many threads
//! execute it (GOAL.md D-05, I8, SC-A13).
//!
//! The parallel implementation is gated behind the `datapar` feature and is
//! disabled on wasm.  When the feature is off (or on wasm) this module
//! compiles the same serial loop that the parallel path uses as its reference.
//! Only `std::thread::scope` is used; there is no data-parallel dependency and
//! no `unsafe`.
#![forbid(unsafe_code)]

/// Target number of work chunks.  The actual chunk size is
/// `ceil(items.len() / PAR_CHUNKS)`, so chunk boundaries are a pure function
/// of the item count and never of the thread count.
#[cfg(any(test, all(feature = "datapar", not(target_family = "wasm"))))]
const PAR_CHUNKS: usize = 64;

/// Map `f` over `items`, returning results in input order.
///
/// `f` receives the item's global index and a reference to the item.  It must
/// be pure and reentrant: it may be called from several threads at once and
/// its result must not depend on when it runs.
///
/// The thread count is bounded by [`std::thread::available_parallelism`].  An
/// explicit override is available through [`par_map_exact_with_threads`], and
/// through the `DATAPAR_THREADS` environment variable for tests and the
/// parity gate; the latter is not a production tuning knob and cannot change
/// the output.
pub fn par_map_exact<T, R>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    run(items, default_threads(), &f)
}

/// Like [`par_map_exact`], but with an explicit thread-count request.
///
/// `threads` only controls how the fixed work chunks are distributed; the
/// returned values are identical for every value.  A request of `0` is
/// treated as `1`.
pub fn par_map_exact_with_threads<T, R>(
    items: &[T],
    threads: usize,
    f: impl Fn(usize, &T) -> R + Sync,
) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    run(items, threads.max(1), &f)
}

/// Apply `f` to every item in place, partitioned by the same fixed work
/// chunks as [`par_map_exact`].  Each item is written only by its own task,
/// so the result does not depend on the thread count.
pub fn par_map_exact_mut<T, F>(items: &mut [T], f: F)
where
    T: Send,
    F: Fn(usize, &mut T) + Sync,
{
    run_mut(items, default_threads(), &f);
}

/// Like [`par_map_exact_mut`], but with an explicit thread-count request.
pub fn par_map_exact_with_threads_mut<T, F>(items: &mut [T], threads: usize, f: F)
where
    T: Send,
    F: Fn(usize, &mut T) + Sync,
{
    run_mut(items, threads.max(1), &f);
}

fn default_threads() -> usize {
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        if let Some(requested) = std::env::var("DATAPAR_THREADS")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .filter(|requested| *requested > 0)
        {
            return requested;
        }
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        1
    }
}

fn run<T, R, F>(items: &[T], threads: usize, f: &F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        if threads <= 1 || items.len() <= 2 {
            serial_map(items, f)
        } else {
            parallel_map(items, threads, f)
        }
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        let _ = threads;
        serial_map(items, f)
    }
}

fn serial_map<T, R, F>(items: &[T], f: &F) -> Vec<R>
where
    F: Fn(usize, &T) -> R,
{
    items
        .iter()
        .enumerate()
        .map(|(index, item)| f(index, item))
        .collect()
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn parallel_map<T, R, F>(items: &[T], threads: usize, f: &F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    let len = items.len();
    if len == 0 {
        return Vec::new();
    }
    let chunk_size = len.div_ceil(PAR_CHUNKS).max(1);
    let chunk_count = len.div_ceil(chunk_size);
    let workers = threads.min(chunk_count).max(1);
    let chunks_per_worker = chunk_count.div_ceil(workers);
    let mut slots: Vec<Option<Vec<R>>> = (0..chunk_count).map(|_| None).collect();
    std::thread::scope(|scope| {
        for (group, out_group) in slots.chunks_mut(chunks_per_worker).enumerate() {
            let base_chunk = group * chunks_per_worker;
            let f = &*f;
            scope.spawn(move || {
                for (offset, slot) in out_group.iter_mut().enumerate() {
                    let start = (base_chunk + offset) * chunk_size;
                    let end = (start + chunk_size).min(len);
                    let mut local = Vec::with_capacity(end - start);
                    for (offset, item) in items[start..end].iter().enumerate() {
                        local.push(f(start + offset, item));
                    }
                    *slot = Some(local);
                }
            });
        }
    });
    let mut out = Vec::with_capacity(len);
    for slot in slots {
        out.extend(slot.expect("every work chunk is filled"));
    }
    out
}

fn run_mut<T, F>(items: &mut [T], threads: usize, f: &F)
where
    T: Send,
    F: Fn(usize, &mut T) + Sync,
{
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        if threads <= 1 || items.len() <= 2 {
            serial_map_mut(items, f);
        } else {
            parallel_map_mut(items, threads, f);
        }
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        let _ = threads;
        serial_map_mut(items, f);
    }
}

fn serial_map_mut<T, F>(items: &mut [T], f: &F)
where
    F: Fn(usize, &mut T),
{
    for (index, item) in items.iter_mut().enumerate() {
        f(index, item);
    }
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn parallel_map_mut<T, F>(items: &mut [T], threads: usize, f: &F)
where
    T: Send,
    F: Fn(usize, &mut T) + Sync,
{
    let len = items.len();
    if len == 0 {
        return;
    }
    let chunk_size = len.div_ceil(PAR_CHUNKS).max(1);
    let chunk_count = len.div_ceil(chunk_size);
    let workers = threads.min(chunk_count).max(1);
    let chunks_per_worker = chunk_count.div_ceil(workers);
    let group_size = chunk_size * chunks_per_worker;
    std::thread::scope(|scope| {
        for (group, group_items) in items.chunks_mut(group_size).enumerate() {
            let base = group * group_size;
            let f = &*f;
            scope.spawn(move || {
                for (offset, item) in group_items.iter_mut().enumerate() {
                    f(base + offset, item);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference<T, R>(items: &[T], f: impl Fn(usize, &T) -> R) -> Vec<R> {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| f(index, item))
            .collect()
    }

    fn workload(index: usize, value: &u64) -> u64 {
        let mut x = value
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(index as u64 + 1);
        x ^= x >> 30;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 27;
        x.wrapping_mul(0x94d0_49bb_1331_11eb) ^ (x >> 31)
    }

    fn inputs(len: usize) -> Vec<u64> {
        (0..len as u64)
            .map(|i| i.wrapping_mul(0x2545_f491_4f6c_dd1d ^ 0xa5a5_a5a5))
            .collect()
    }

    #[test]
    fn empty_input_yields_no_results() {
        let out: Vec<u64> = par_map_exact(&[], workload);
        assert!(out.is_empty());
    }

    #[test]
    fn matches_serial_reference_for_sizes_and_thread_counts() {
        for len in [0usize, 1, 2, 3, 7, 63, 64, 65, 127, 128, 129, 1000] {
            let items = inputs(len);
            let expected = reference(&items, workload);
            let parallel = par_map_exact(&items, workload);
            assert_eq!(parallel, expected, "default path, len {len}");
            for threads in [0usize, 1, 2, 3, 4, 8, 64, 1000] {
                let got = par_map_exact_with_threads(&items, threads, workload);
                assert_eq!(got, expected, "threads {threads}, len {len}");
            }
        }
    }

    #[test]
    fn chunk_boundaries_of_the_fixed_decomposition_are_exact() {
        let chunk = 1000usize.div_ceil(PAR_CHUNKS).max(1);
        for len in [
            chunk - 1,
            chunk,
            chunk + 1,
            chunk * 2 - 1,
            chunk * 2,
            chunk * 2 + 1,
        ] {
            let items = inputs(len);
            let expected = reference(&items, workload);
            for threads in [1usize, 2, 4, 17] {
                assert_eq!(
                    par_map_exact_with_threads(&items, threads, workload),
                    expected,
                    "len {len}, threads {threads}"
                );
            }
        }
    }

    #[test]
    fn repeated_runs_are_identical() {
        let items = inputs(513);
        let expected = reference(&items, workload);
        for _ in 0..8 {
            assert_eq!(par_map_exact_with_threads(&items, 4, workload), expected);
        }
    }

    #[test]
    fn index_is_the_global_input_position() {
        let items = inputs(257);
        let seen = par_map_exact_with_threads(&items, 4, |index, _| index);
        assert_eq!(seen, (0..items.len()).collect::<Vec<_>>());
    }

    #[test]
    fn mut_map_matches_serial_reference_for_sizes_and_thread_counts() {
        for len in [0usize, 1, 2, 3, 7, 63, 64, 65, 127, 128, 129, 1000] {
            let source = inputs(len);
            let expected: Vec<u64> = source
                .iter()
                .enumerate()
                .map(|(index, value)| workload(index, value))
                .collect();
            for threads in [0usize, 1, 2, 3, 4, 8, 64, 1000] {
                let mut items = source.clone();
                par_map_exact_with_threads_mut(&mut items, threads, |index, value| {
                    *value = workload(index, value);
                });
                assert_eq!(items, expected, "threads {threads}, len {len}");
            }
        }
    }

    #[test]
    fn mut_map_index_is_the_global_input_position() {
        for len in [3usize, 65, 257, 1000] {
            let mut items: Vec<usize> = vec![usize::MAX; len];
            par_map_exact_with_threads_mut(&mut items, 4, |index, slot| {
                *slot = index;
            });
            assert_eq!(items, (0..len).collect::<Vec<_>>(), "len {len}");
        }
    }
}
