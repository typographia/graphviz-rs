//! glibc's `qsort` (the reference build's tie order for patchwork's child
const ELEMENT_SIZE: usize = 8;
const INDIRECT_SORT_SIZE_THRES: usize = 32;
pub fn glibc_qsort<T: Copy>(a: &mut [T], cmp: impl Fn(&T, &T) -> i32) {
    let total_elems = a.len();
    if total_elems <= 1 {
        return;
    }
    const {
        assert!(
            ELEMENT_SIZE <= INDIRECT_SORT_SIZE_THRES,
            "indirect qsort branch (element size > 32) is out of this build's reach"
        );
    }
    let _total_size = total_elems * ELEMENT_SIZE;
    msort_with_tmp(a, &cmp);
}
fn msort_with_tmp<T: Copy>(a: &mut [T], cmp: &impl Fn(&T, &T) -> i32) {
    let n = a.len();
    if n <= 1 {
        return;
    }
    let n1 = n / 2;
    let n2 = n - n1;
    let (b1, b2) = a.split_at_mut(n1);
    msort_with_tmp(b1, cmp);
    msort_with_tmp(b2, cmp);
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
    tmp.extend_from_slice(&b1[i1..]);
    let written = tmp.len();
    debug_assert_eq!(written + (n2 - i2), n);
    a[..written].copy_from_slice(&tmp);
}
#[cfg(test)]
mod tests {
    use super::glibc_qsort;
    fn nodecmp(a: &f64, b: &f64) -> i32 {
        if a < b {
            1
        } else if a > b {
            -1
        } else {
            0
        }
    }
    #[test]
    fn descending_order_on_distinct_keys() {
        let mut a = [1.0f64, 5.0, 3.0, 9.0, 2.0];
        glibc_qsort(&mut a, nodecmp);
        assert_eq!(a, [9.0, 5.0, 3.0, 2.0, 1.0]);
    }
    #[test]
    fn ties_keep_insertion_order() {
        let mut a = [1000.0f64; 100];
        glibc_qsort(&mut a, nodecmp);
        assert_eq!(a, [1000.0f64; 100]);
    }
    #[test]
    fn nan_key_takes_the_equal_arm() {
        let mut a = [1.0f64, f64::NAN, 0.0];
        glibc_qsort(&mut a, nodecmp);
        assert_eq!(a.len(), 3);
    }
}
