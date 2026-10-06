//! The three RNG streams the M2 engines consume (design
//! `2026-10-03-m2-all-engines-design.md` §4), transcribed once.
//!
//! * [`GlibcRand`] — glibc `srand`/`rand`, the TYPE_3 additive-feedback
//!   generator (31-word state, `r[i] = r[i-3] + r[i-31] mod 2^32`, output
//!   `(unsigned)r[i] >> 1`), seeded by the 16807 LCG warmup (`state[i] =
//!   16807·state[i-1] mod 2147483647`) plus 310 discarded draws.  The signed
//!   31-bit warmup is reproduced with `i32` arithmetic (Rust's `/`/`%`
//!   truncate toward zero exactly like C, so negative seed words — any seed
//!   with bit 31 set — take the same negative-word path glibc does).  The
//!   additive step itself is 32-bit wrapping.
//! * [`Lcg48`] — glibc `srand48`/`drand48`: `X ← (0x5DEECE66D·X + 0xB) mod
//!   2^48`; `srand48(seed)` sets `X = (seed & 0xffffffff) << 16 | 0x330E`
//!   (glibc `__srand48_r` masks a 64-bit `long` seed to 32 bits);
//!   `drand48` returns the NEW state as `X / 2^48` — an exact power-of-two
//!   scaling of a ≤48-bit integer, so the double is the correctly rounded
//!   (and here exactly representable) value, matching glibc's bit assembly
//!   (probe-verified: `cross-validate/c_harness/rng_probe.c`).
//! * [`RkState`] — the bundled randomkit 1.3 MT19937
//!   (`lib/neatogen/randomkit.c:76-169`): `rk_seed`'s Knuth initializer,
//!   `rk_random`'s twist + tempering, `rk_ulong`'s two-word concatenation
//!   (LP64), and `rk_interval`'s masked-rejection loop with the ≤32-bit
//!   single-word fast path.
//!
//! Everything is deterministic and allocation-free; no `unsafe`, no
//! dependencies (RULEBOOK §1).  The bit-compare gate lives in
//! `graphviz/tests/rng_c.rs` against the committed C probe's streams.

/// glibc `srand`/`rand` (TYPE_3, `rand_deg = 31`, `rand_sep = 3`).
pub struct GlibcRand {
    state: [i32; 31],
    /// glibc `fptr` — the slot `r[i-3]` is added into.
    f: usize,
    /// glibc `rptr` — the slot `r[i-31]` is read from.
    r: usize,
}

impl GlibcRand {
    /// `srand(seed)` (`__srandom_r`, glibc stdlib/random_r.c): seed 0 means
    /// 1; `state[0] = (int32)seed`; the 16807 warmup fills 1..31; 310
    /// (`rand_deg * 10`) draws are discarded.
    pub fn new(seed: u32) -> Self {
        let mut rng = Self { state: [0; 31], f: 0, r: 0 };
        rng.srand(seed);
        rng
    }

    /// Re-seed in place (the glibc entry points are stateful; engines reseed
    /// per solver entry).
    pub fn srand(&mut self, seed: u32) {
        let seed = if seed == 0 { 1 } else { seed };
        self.state[0] = seed as i32;
        let mut word = self.state[0];
        for slot in self.state.iter_mut().skip(1) {
            // state[i] = (16807 * state[i-1]) % 2147483647, in glibc's
            // overflow-avoiding spelling.
            let hi = word / 127773;
            let lo = word % 127773;
            let mut next = 16807i64 * lo as i64 - 2836i64 * hi as i64;
            if next < 0 {
                next += 2147483647;
            }
            word = next as i32;
            *slot = word;
        }
        self.f = 3;
        self.r = 0;
        for _ in 0..310 {
            self.rand();
        }
    }

    /// `rand()`: `*fptr += (uint32)*rptr` mod 2^32, output `>> 1`, both
    /// pointers advancing with wraparound (glibc `__random_r`).
    pub fn rand(&mut self) -> i32 {
        let val = (self.state[self.f] as u32).wrapping_add(self.state[self.r] as u32);
        self.state[self.f] = val as i32;
        self.f += 1;
        if self.f >= 31 {
            self.f = 0;
        }
        self.r += 1;
        if self.r >= 31 {
            self.r = 0;
        }
        (val >> 1) as i32
    }

    /// C's `drand()` spelling (lib/sparse/general.c:25-28):
    /// `rand() / (double)RAND_MAX`.
    pub fn drand(&mut self) -> f64 {
        self.rand() as f64 / 2147483647.0
    }
}

impl Clone for GlibcRand {
    fn clone(&self) -> Self {
        GlibcRand { state: self.state, f: self.f, r: self.r }
    }
}

impl Default for GlibcRand {
    /// glibc's process-start state: `rand()` without any `srand` call is the
    /// `srand(1)` state (the probe's `rand-default` and `rand-1` streams are
    /// byte-identical).  Engines that never reseed ride this state.
    fn default() -> Self {
        Self::new(1)
    }
}

/// glibc `srand48`/`drand48` — the 48-bit multiplicative LCG.
#[derive(Clone)]
pub struct Lcg48 {
    x: u64,
}

impl Lcg48 {
    /// `srand48(seed)`: `X = (seed & 0xffffffff) << 16 | 0x330E`.
    /// glibc `__srand48_r` masks a 64-bit `long int` seed down to 32 bits
    /// ("the standards say we only have 32 bits"); callers pass the raw C
    /// `long` bit pattern.
    pub fn new(seed: i64) -> Self {
        let seed = (seed as u64) & 0xffff_ffff;
        Self { x: (seed << 16) | 0x330e }
    }

    /// The state glibc's `drand48()` starts from when `srand48` was never
    /// called: the static `rand48_xsubi` is zero-initialized, so X = 0 and
    /// the first draw is `c / 2^48 = 11 / 2^48 ≈ 3.9e-14` (probe-pinned:
    /// the reference's nop z-jitter prints `z=0.000000` for the first
    /// jitter, not `srand48(0)`'s 0.77 first draw).
    pub fn unseeded() -> Self {
        Self { x: 0 }
    }

    /// Advance and return the new 48-bit state.
    pub fn next_x(&mut self) -> u64 {
        self.x = (0x5dee_ce66du64.wrapping_mul(self.x).wrapping_add(0xb)) & 0xffff_ffff_ffff;
        self.x
    }

    /// `drand48()`: the new state scaled by 2^-48 (exact: the state is a
    /// 48-bit integer, so the quotient is exactly representable).
    pub fn next_f64(&mut self) -> f64 {
        self.next_x() as f64 / 281474976710656.0
    }
}

/// randomkit 1.3 MT19937 (`lib/neatogen/randomkit.c`), as consumed by
/// `mode=sgd` (`rk_seed(0, &rstate)` at sgd.c:213, `rk_interval(i, rstate)`
/// at sgd.c:32).
pub struct RkState {
    key: [u32; 624],
    pos: usize,
}

const RK_N: usize = 624;
const RK_M: usize = 397;
const RK_MATRIX_A: u32 = 0x9908_b0df;
const RK_UPPER_MASK: u32 = 0x8000_0000;
const RK_LOWER_MASK: u32 = 0x7fff_ffff;

impl RkState {
    /// `rk_seed` (randomkit.c:76-88): Knuth's PRNG initializer.
    pub fn new(seed: u64) -> Self {
        let mut key = [0u32; RK_STATE_LEN];
        let mut seed = (seed & 0xffff_ffff) as u32;
        for (pos, slot) in key.iter_mut().enumerate() {
            *slot = seed;
            seed = 1812433253u32
                .wrapping_mul(seed ^ (seed >> 30))
                .wrapping_add(pos as u32 + 1);
        }
        Self { key, pos: RK_STATE_LEN }
    }

    /// `rk_random` (randomkit.c:97-128): regenerate when exhausted, then
    /// temper.
    pub fn random(&mut self) -> u32 {
        if self.pos == RK_STATE_LEN {
            let mut i = 0;
            while i < RK_N - RK_M {
                let y = (self.key[i] & RK_UPPER_MASK) | (self.key[i + 1] & RK_LOWER_MASK);
                self.key[i] = self.key[i + RK_M]
                    ^ (y >> 1)
                    ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
                i += 1;
            }
            while i < RK_N - 1 {
                let y = (self.key[i] & RK_UPPER_MASK) | (self.key[i + 1] & RK_LOWER_MASK);
                self.key[i] = self.key[i + RK_M - RK_N]
                    ^ (y >> 1)
                    ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
                i += 1;
            }
            let y = (self.key[RK_N - 1] & RK_UPPER_MASK) | (self.key[0] & RK_LOWER_MASK);
            self.key[RK_N - 1] =
                self.key[RK_M - 1] ^ (y >> 1) ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
            self.pos = 0;
        }
        let mut y = self.key[self.pos];
        self.pos += 1;
        // Tempering.
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// `rk_ulong` (randomkit.c:130-137): on LP64 two words concatenated,
    /// first draw high.
    pub fn ulong(&mut self) -> u64 {
        ((self.random() as u64) << 32) | self.random() as u64
    }

    /// `rk_interval` (randomkit.c:139-169): mask = smallest 2^k-1 ≥ max,
    /// rejection-sampled; `max == 0` short-circuits to 0 and burns no draws;
    /// `max ≤ 0xffffffff` burns one word per attempt, wider maxima burn two
    /// (`rk_ulong`).
    pub fn interval(&mut self, max: u64) -> u64 {
        if max == 0 {
            return 0;
        }
        let mut mask = max;
        mask |= mask >> 1;
        mask |= mask >> 2;
        mask |= mask >> 4;
        mask |= mask >> 8;
        mask |= mask >> 16;
        mask |= mask >> 32;
        loop {
            let value = if max <= 0xffff_ffff {
                (self.random() as u64) & mask
            } else {
                self.ulong() & mask
            };
            if value <= max {
                return value;
            }
        }
    }
}

const RK_STATE_LEN: usize = 624;

// ---------------------------------------------------------------------------
// The process RNG streams (C's process globals)
// ---------------------------------------------------------------------------

// C's `drand48`/`rand` state is PROCESS state, not per-graph state: neato's
// `checkStart` seeds `srand48(seed)` per component and the stream continues
// from there — including ACROSS graphs of one multi-graph invocation, and
// the init-time jitter draws of a LATER graph land on the continued state
// (rng-contract.allium Drand48ConsumerSites / neato.allium W5Drand48DrawOrder).
// The carrier is the RENDER_ERROR/GRAPH_ONCE precedent (C globals →
// thread-local Cell/RefCell, never `static mut`, RULEBOOK §1); the CLI resets
// both streams at `run()` start (one invocation = one process), which keeps
// in-process tests deterministic at the same per-invocation semantics.
//
// The nop path deliberately keeps its own fresh `Lcg48::unseeded()` per call
// (W1's pinned shape): nop never seeds, so on a single-graph run — every
// gate — the two spellings coincide.

use std::cell::RefCell;

thread_local! {
    static DRAND48: RefCell<Lcg48> = RefCell::new(Lcg48::unseeded());
    static GLIBC_RAND: RefCell<GlibcRand> = RefCell::new(GlibcRand::default());
}

/// `drand48()` — one draw from the process stream.
pub fn process_drand48() -> f64 {
    DRAND48.with(|s| s.borrow_mut().next_f64())
}

/// `srand48(seed)` — reseed the process drand48 stream (every checkStart
/// exit; StartSeedRule).
pub fn process_srand48(seed: i64) {
    DRAND48.with(|s| *s.borrow_mut() = Lcg48::new(seed));
}

/// `rand()` — one draw from the process stream (never reseeded by neato).
pub fn process_rand() -> i32 {
    GLIBC_RAND.with(|s| s.borrow_mut().rand())
}

/// Reset both streams to the process-start state (`drand48` zero-init X=0,
/// `rand` the srand(1) state) — one invocation, one process.
pub fn reset_process_streams() {
    DRAND48.with(|s| *s.borrow_mut() = Lcg48::unseeded());
    GLIBC_RAND.with(|s| *s.borrow_mut() = GlibcRand::default());
}

/// Take both streams out (the neato engine works on local copies across a
/// layout call and stores them back — C's globals continue across graphs).
pub fn take_process_streams() -> (Lcg48, GlibcRand) {
    // C's `drand48` zero-init state IS `Lcg48::unseeded()`, so the replace
    // target is the same value clippy's take() would suggest — the spelling
    // is the semantics (take both streams out, fresh state back in)
    let d = DRAND48.with(|s| {
        let old = s.borrow_mut().clone();
        *s.borrow_mut() = Lcg48::unseeded();
        old
    });
    let r = GLIBC_RAND.with(|s| {
        let old = s.borrow().clone();
        *s.borrow_mut() = GlibcRand::default();
        old
    });
    (d, r)
}

/// Store both streams back (see [`take_process_streams`]).
pub fn store_process_streams(drand48: &Lcg48, rand: &GlibcRand) {
    DRAND48.with(|s| *s.borrow_mut() = drand48.clone());
    GLIBC_RAND.with(|s| *s.borrow_mut() = rand.clone());
}
