//! C1 と C2 の証明。すべての測定の値を調べる
use super::*;

fn frame(t: u16, h: u16) -> [u8; 6] {
    let ([t0, t1], [h0, h1]) = (t.to_be_bytes(), h.to_be_bytes());
    [t0, t1, crc8([t0, t1]), h0, h1, crc8([h0, h1])]
}

/// 実装とは別に、ビット列の割り算として書いた CRC-8
#[kani::proof]
#[kani::unwind(17)]
fn crc_is_the_remainder_of_the_division() {
    let bytes: [u8; 2] = kani::any();
    let mut remainder = (u32::from(u16::from_be_bytes(bytes)) << 8) ^ 0xFF_0000;
    for i in (8..24).rev() {
        if remainder >> i & 1 == 1 {
            remainder ^= 0x131 << (i - 8);
        }
    }
    assert!(u32::from(crc8(bytes)) == remainder);
}

/// span × raw / 65535 との差が 0.5 以下
fn is_rounded(value: i64, span: i64, raw: u16) -> bool {
    (2 * (value * 65_535 - span * i64::from(raw))).abs() <= 65_535
}

#[kani::proof]
#[kani::unwind(9)]
fn c1_converts_to_hundredths() {
    let (t, h): (u16, u16) = (kani::any(), kani::any());
    let Ok(Climate { centi_celsius, centi_percent }) = parse_measurement(frame(t, h)) else { panic!("CRC は合っている") };
    assert!(is_rounded(i64::from(centi_celsius) + 4_500, 17_500, t));
    let percent = i64::from(centi_percent);
    assert!(match percent {
        0 => 2 * 12_500 * i64::from(h) <= (2 * 600 + 1) * 65_535,
        10_000 => 2 * 12_500 * i64::from(h) >= (2 * 10_600 - 1) * 65_535,
        _ => percent < 10_000 && is_rounded(percent + 600, 12_500, h),
    });
}

#[kani::proof]
#[kani::unwind(9)]
fn c2_detects_a_flipped_bit() {
    let mut frame = frame(kani::any(), kani::any());
    let bit: usize = kani::any();
    kani::assume(bit < 48);
    frame[bit / 8] ^= 1 << (bit % 8);
    assert!(parse_measurement(frame) == Err(CrcMismatch));
}
