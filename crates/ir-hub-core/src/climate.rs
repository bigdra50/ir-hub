/// 0.01 の単位の温度（℃）と相対湿度（%）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Climate {
    /// −4500〜13000
    pub centi_celsius: i32,
    /// 0〜10000
    pub centi_percent: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrcMismatch;

/// SHT41 の測定の応答。温度 2 バイト、その CRC、湿度 2 バイト、その CRC（上位バイトが先）
pub fn parse_measurement(frame: [u8; 6]) -> Result<Climate, CrcMismatch> {
    let [t0, t1, t_crc, h0, h1, h_crc] = frame;
    if crc8([t0, t1]) != t_crc || crc8([h0, h1]) != h_crc {
        return Err(CrcMismatch);
    }
    Ok(Climate {
        centi_celsius: scale(17_500, [t0, t1]) - 4_500,
        centi_percent: (scale(12_500, [h0, h1]) - 600).clamp(0, 10_000) as u16,
    })
}

/// span × raw / 65535 の四捨五入。span は 32767 以下（積が u32 に、商が i32 に収まる）
fn scale(span: u32, raw: [u8; 2]) -> i32 {
    ((span * u32::from(u16::from_be_bytes(raw)) + 32_767) / 65_535) as i32
}

/// 多項式 0x31、初期値 0xFF
fn crc8(bytes: [u8; 2]) -> u8 {
    bytes.iter().fold(0xFF, |crc, byte| (0..8).fold(crc ^ byte, |crc, _| if crc & 0x80 == 0 { crc << 1 } else { (crc << 1) ^ 0x31 }))
}

#[cfg(kani)]
mod proofs;
