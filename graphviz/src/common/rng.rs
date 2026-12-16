//! The three RNG streams the M2 engines consume (design
pub struct GlibcRand {
    state: [i32; 31],
    f: usize,
    r: usize,
}
impl GlibcRand {
    pub fn new(seed: u32) -> Self {
        let mut rng = Self {
            state: [0; 31],
            f: 0,
            r: 0,
        };
        rng.srand(seed);
        rng
    }
    pub fn srand(&mut self, seed: u32) {
        let seed = if seed == 0 { 1 } else { seed };
        self.state[0] = seed as i32;
        let mut word = self.state[0];
        for slot in self.state.iter_mut().skip(1) {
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
    pub fn drand(&mut self) -> f64 {
        self.rand() as f64 / 2147483647.0
    }
}
impl Clone for GlibcRand {
    fn clone(&self) -> Self {
        GlibcRand {
            state: self.state,
            f: self.f,
            r: self.r,
        }
    }
}
impl Default for GlibcRand {
    fn default() -> Self {
        Self::new(1)
    }
}
#[derive(Clone)]
pub struct Lcg48 {
    x: u64,
}
impl Lcg48 {
    pub fn new(seed: i64) -> Self {
        let seed = (seed as u64) & 0xffff_ffff;
        Self {
            x: (seed << 16) | 0x330e,
        }
    }
    pub fn unseeded() -> Self {
        Self { x: 0 }
    }
    pub fn next_x(&mut self) -> u64 {
        self.x = (0x5dee_ce66du64.wrapping_mul(self.x).wrapping_add(0xb)) & 0xffff_ffff_ffff;
        self.x
    }
    pub fn next_f64(&mut self) -> f64 {
        self.next_x() as f64 / 281474976710656.0
    }
}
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
    pub fn new(seed: u64) -> Self {
        let mut key = [0u32; RK_STATE_LEN];
        let mut seed = (seed & 0xffff_ffff) as u32;
        for (pos, slot) in key.iter_mut().enumerate() {
            *slot = seed;
            seed = 1812433253u32
                .wrapping_mul(seed ^ (seed >> 30))
                .wrapping_add(pos as u32 + 1);
        }
        Self {
            key,
            pos: RK_STATE_LEN,
        }
    }
    pub fn random(&mut self) -> u32 {
        if self.pos == RK_STATE_LEN {
            let mut i = 0;
            while i < RK_N - RK_M {
                let y = (self.key[i] & RK_UPPER_MASK) | (self.key[i + 1] & RK_LOWER_MASK);
                self.key[i] =
                    self.key[i + RK_M] ^ (y >> 1) ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
                i += 1;
            }
            while i < RK_N - 1 {
                let y = (self.key[i] & RK_UPPER_MASK) | (self.key[i + 1] & RK_LOWER_MASK);
                self.key[i] =
                    self.key[i + RK_M - RK_N] ^ (y >> 1) ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
                i += 1;
            }
            let y = (self.key[RK_N - 1] & RK_UPPER_MASK) | (self.key[0] & RK_LOWER_MASK);
            self.key[RK_N - 1] =
                self.key[RK_M - 1] ^ (y >> 1) ^ ((y & 1).wrapping_neg() & RK_MATRIX_A);
            self.pos = 0;
        }
        let mut y = self.key[self.pos];
        self.pos += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    pub fn ulong(&mut self) -> u64 {
        ((self.random() as u64) << 32) | self.random() as u64
    }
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
use std::cell::RefCell;
thread_local! { static DRAND48: RefCell<Lcg48> = RefCell::new(Lcg48::unseeded());
static GLIBC_RAND: RefCell<GlibcRand> = RefCell::new(GlibcRand::default()); }
pub fn process_drand48() -> f64 {
    DRAND48.with(|s| s.borrow_mut().next_f64())
}
pub fn process_srand48(seed: i64) {
    DRAND48.with(|s| *s.borrow_mut() = Lcg48::new(seed));
}
pub fn process_rand() -> i32 {
    GLIBC_RAND.with(|s| s.borrow_mut().rand())
}
pub fn reset_process_streams() {
    DRAND48.with(|s| *s.borrow_mut() = Lcg48::unseeded());
    GLIBC_RAND.with(|s| *s.borrow_mut() = GlibcRand::default());
}
pub fn take_process_streams() -> (Lcg48, GlibcRand) {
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
pub fn store_process_streams(drand48: &Lcg48, rand: &GlibcRand) {
    DRAND48.with(|s| *s.borrow_mut() = drand48.clone());
    GLIBC_RAND.with(|s| *s.borrow_mut() = rand.clone());
}
