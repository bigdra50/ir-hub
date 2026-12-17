//! 温湿度の例。C1 と C2 は src/climate/proofs.rs で証明する
use ir_hub_core::*;

/// Sensirion のデータシートの CRC の例
#[test]
fn crc_of_the_datasheet() {
    assert_eq!(parse_measurement([0xBE, 0xEF, 0x92, 0xBE, 0xEF, 0x92]), Ok(Climate { centi_celsius: 8552, centi_percent: 8723 }));
    assert_eq!(parse_measurement([0xBE, 0xEF, 0x93, 0xBE, 0xEF, 0x92]), Err(CrcMismatch));
    assert_eq!(parse_measurement([0xBE, 0xEF, 0x92, 0xBE, 0xEE, 0x92]), Err(CrcMismatch));
}

#[test]
fn ends_of_the_range() {
    assert_eq!(parse_measurement([0, 0, 0x81, 0, 0, 0x81]), Ok(Climate { centi_celsius: -4500, centi_percent: 0 }));
    assert_eq!(parse_measurement([0xFF, 0xFF, 0xAC, 0xFF, 0xFF, 0xAC]), Ok(Climate { centi_celsius: 13000, centi_percent: 10000 }));
}
