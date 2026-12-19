//! Fixed deterministic workload for the T-143 parallel-parity gate.
//!
//! Run under `DATAPAR_THREADS=1`, `2` and `4`; the printed line must be
//! byte-identical because [`par_map_exact`] decomposes work by item count
//! only and never reduces across items.
//!
//! ```text
//! cargo run -q -p graphviz-rs --example datapar_parity --features datapar
//! ```

use graphviz::common::datapar::par_map_exact;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const ITEMS: usize = 4099;

fn mix(index: usize, value: &u64) -> u64 {
    let mut x = value
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(index as u64 + 1);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x.wrapping_mul(0x94d0_49bb_1331_11eb) ^ (x >> 31)
}

fn main() {
    let items: Vec<u64> = (0..ITEMS as u64)
        .map(|i| i.wrapping_mul(0x2545_f491_4f6c_dd1d ^ 0xa5a5_a5a5))
        .collect();
    let results = par_map_exact(&items, mix);
    let mut hash = FNV_OFFSET;
    for (index, value) in results.iter().enumerate() {
        for byte in (index as u64).to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
        for byte in value.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
    }
    println!("items={} hash={hash:016x}", results.len());
}
