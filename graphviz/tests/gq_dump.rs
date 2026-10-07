//! Temporary: the all-ties permutation dump for the circo degrees.
use graphviz::common::glibc_qsort::glibc_qsort;

#[test]
fn all_ties_dump() {
    for n in 2..=24usize {
        let mut a: Vec<u32> = (0..n as u32).collect();
        glibc_qsort(&mut a, |x: &u32, y: &u32| {
            if x < y {
                1
            } else if x > y {
                -1
            } else {
                0
            }
        });
        let line: Vec<String> = a.iter().map(|v| v.to_string()).collect();
        println!("n={}: {}", n, line.join(" "));
    }
}
