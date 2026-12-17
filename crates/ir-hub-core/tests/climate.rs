//! 温湿度の性質 C1、C2 と、出力の行の形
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

#[test]
fn lines() {
    let env = |centi_celsius, centi_percent| Line::Env(Climate { centi_celsius, centi_percent }).to_string();
    assert_eq!(Line::Ir(&[3400, 1700, 425]).to_string(), "ir 3400 1700 425");
    assert_eq!(Line::IrOverflow.to_string(), "ir-overflow");
    assert_eq!(Line::from(Recording::Complete(&[425])), Line::Ir(&[425]));
    assert_eq!(Line::from(Recording::Overflow), Line::IrOverflow);
    assert_eq!(Line::IrLost(3).to_string(), "ir-lost 3");
    assert_eq!(env(2345, 4807), "env 23.45 48.07");
    assert_eq!(env(5, 10000), "env 0.05 100.00");
    assert_eq!(env(-5, 0), "env -0.05 0.00");
    assert_eq!(env(-1230, 900), "env -12.30 9.00");
    assert_eq!(Line::EnvError(SensorError::Bus).to_string(), "env-error bus");
    assert_eq!(Line::EnvError(SensorError::Crc).to_string(), "env-error crc");
    assert_eq!(Line::Sent(531).to_string(), "sent 531");
    assert_eq!(Line::SendError.to_string(), "send-error");
    assert_eq!(Line::InvalidSend.to_string(), "invalid-send");
}
