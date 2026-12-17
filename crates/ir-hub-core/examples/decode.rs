//! ファームウェアの出力を標準入力から読み、信号の行だけ、推定したタイミングとフレームの中身を添えて出す。
//!   cargo run -p ir-hub-core --example decode < 記録
use std::io::{self, BufRead};

use ir::{decode, infer_timing, to_bytes, BitOrder, Signal};

fn main() -> io::Result<()> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let line = line.trim();
        match line.strip_prefix("ir ") {
            Some(durations) => println!("{}", describe(durations)),
            None => println!("{line}"),
        }
    }
    Ok(())
}

fn describe(durations: &str) -> String {
    let Ok(durations_us) = durations.split(' ').map(str::parse).collect::<Result<Vec<u32>, _>>() else {
        return format!("数字として読めない: {durations}");
    };
    let count = durations_us.len();
    let signal = match Signal::new(durations_us) {
        Ok(signal) => signal,
        Err(e) => return format!("信号 {count} 個: {e}"),
    };
    let timing = match infer_timing(&signal) {
        Ok(timing) => timing,
        Err(e) => return format!("信号 {count} 個: {e}: {:?}", signal.durations_us()),
    };
    let body = match decode(&signal, &timing) {
        Ok(message) => message.frames().iter().map(|bits| format!("\n  {:3} ビット  {}", bits.len(), dump(bits))).collect(),
        Err(e) => format!("\n  {e}: {:?}", signal.durations_us()),
    };
    format!("信号 {count} 個 {:?}{body}", *timing)
}

/// 8 の倍数なら、下位ビットから送るものとして 16 進。それ以外はビットを送る順に並べる
fn dump(bits: &[bool]) -> String {
    match to_bytes(bits, BitOrder::LsbFirst) {
        Some(bytes) => bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" "),
        None => bits.iter().map(|&bit| if bit { '1' } else { '0' }).collect(),
    }
}
