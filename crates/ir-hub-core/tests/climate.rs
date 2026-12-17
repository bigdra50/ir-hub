//! 温湿度の性質 C1、C2
use ir_hub_core::*;
use proptest::prelude::*;

/// 多項式 0x31、初期値 0xFF の CRC-8。実装とは別に、ビット列の割り算として書く
fn crc(bytes: [u8; 2]) -> u8 {
    let dividend = (u32::from(u16::from_be_bytes(bytes)) << 8) ^ 0xFF_0000;
    let remainder = (8..24).rev().fold(dividend, |r, i| if r >> i & 1 == 1 { r ^ (0x131 << (i - 8)) } else { r });
    remainder as u8
}

fn frame(t: u16, h: u16) -> [u8; 6] {
    let ([t0, t1], [h0, h1]) = (t.to_be_bytes(), h.to_be_bytes());
    [t0, t1, crc([t0, t1]), h0, h1, crc([h0, h1])]
}

/// Sensirion のデータシートの例
#[test]
fn crc_of_the_datasheet() {
    assert_eq!(crc([0xBE, 0xEF]), 0x92);
    assert!(parse_measurement([0xBE, 0xEF, 0x92, 0xBE, 0xEF, 0x92]).is_ok());
}

proptest! {
    #[test]
    fn c1_converts_to_hundredths(t in any::<u16>(), h in any::<u16>()) {
        let c = parse_measurement(frame(t, h)).unwrap();
        let celsius = -45.0 + 175.0 * f64::from(t) / 65535.0;
        let percent = (-6.0 + 125.0 * f64::from(h) / 65535.0).clamp(0.0, 100.0);
        prop_assert!((f64::from(c.centi_celsius) - celsius * 100.0).abs() <= 0.500_001, "{:?} {}", c, celsius);
        prop_assert!((f64::from(c.centi_percent) - percent * 100.0).abs() <= 0.500_001, "{:?} {}", c, percent);
    }

    #[test]
    fn c2_detects_a_flipped_bit(t in any::<u16>(), h in any::<u16>(), bit in 0..48usize) {
        let mut f = frame(t, h);
        f[bit / 8] ^= 1 << (bit % 8);
        prop_assert_eq!(parse_measurement(f), Err(CrcMismatch));
    }
}

#[test]
fn ends_of_the_range() {
    assert_eq!(parse_measurement(frame(0, 0)), Ok(Climate { centi_celsius: -4500, centi_percent: 0 }));
    assert_eq!(parse_measurement(frame(u16::MAX, u16::MAX)), Ok(Climate { centi_celsius: 13000, centi_percent: 10000 }));
}
