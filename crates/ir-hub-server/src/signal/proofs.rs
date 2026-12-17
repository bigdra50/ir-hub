//! S3 の証明。すべての長さの組を調べる
use super::*;

#[kani::proof]
fn s3_is_symmetric_and_accepts_small_errors() {
    let (a, b): (u16, u16) = (kani::any(), kani::any());
    assert!(is_close(a, b) == is_close(b, a));
    assert!(a.abs_diff(b) > SAME_US || is_close(a, b));
}

/// 1 のスペースは 0 のスペースの 2 倍以上ある
#[kani::proof]
fn s3_tells_bits_apart() {
    let (zero, one): (u16, u16) = (kani::any(), kani::any());
    kani::assume(zero > SAME_US && zero <= u16::MAX / 2 && one >= 2 * zero);
    assert!(!is_close(zero, one));
}
