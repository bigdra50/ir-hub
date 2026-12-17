//! 赤外線 LED

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};
use embassy_time::{Duration, Timer};
use esp_hal::{
    gpio,
    rmt::{CarrierConfig, PulseCode, TxChannel, TxConfig, TxError},
    time::Rate,
    Async,
};
use heapless::Vec;
use ir_hub_core::{segments, InvalidSend, Level, Line, Segment, SendReader, SIGNAL_END_US};

use crate::{output::Queue, MAX_DURATIONS};

/// 1 つの信号の RMT の符号の数の上限。segments は長さの数の 2 倍以下の区間を返し、符号は 2 区間ずつを持つ
const MAX_CODES: usize = MAX_DURATIONS;

/// 点灯の割合。LED に流れる電流の平均を抑える。リモコンで広く使われる 1/3 に近い値
const CARRIER_DUTY_PERCENT: u8 = 33;

/// 続けて送った信号が、受け手で 1 つにつながらないようにする
const GAP: Duration = Duration::from_micros(SIGNAL_END_US);

pub type SharedTransmitter = Mutex<CriticalSectionRawMutex, Transmitter>;

pub struct Transmitter {
    channel: TxChannel<'static, Async>,
    codes: Vec<PulseCode, MAX_CODES>,
}

/// 赤外線 LED の電流は、短い点滅を前提に決めてある。送信していない間は消灯にする（idle_level）
pub fn config() -> TxConfig {
    let carrier = CarrierConfig::default().with_frequency(Rate::from_khz(38)).with_duty_percent(CARRIER_DUTY_PERCENT);
    TxConfig::default().with_tick_rate(Rate::from_mhz(1)).with_idle_level(gpio::Level::Low).with_carrier(carrier)
}

impl Transmitter {
    pub const fn new(channel: TxChannel<'static, Async>) -> Self {
        Transmitter { channel, codes: Vec::new() }
    }

    /// 送り終えるまで待つ（エアコンの信号で約 0.4 秒）
    async fn transmit(&mut self, durations_us: &[u16]) -> Result<(), TxError> {
        let mut segments = segments(durations_us);
        self.codes.clear();
        while let Some(first) = segments.next() {
            // 区間が奇数個なら、最後のマークの後に短い消灯を入れる。長さ 0 は符号の列の終わりの印になる
            let second = segments.next().unwrap_or(Segment { level: Level::Space, us: first.us });
            // 数の上限は MAX_CODES の説明のとおり
            let _ = self.codes.push(PulseCode::new(led(first.level), first.us, led(second.level), second.us));
        }
        let result = self.channel.transmit_async(&self.codes).await;
        Timer::after(GAP).await;
        result
    }
}

fn led(level: Level) -> gpio::Level {
    match level {
        Level::Mark => gpio::Level::High,
        Level::Space => gpio::Level::Low,
    }
}

/// 届いたバイト列を読み、`send` の行ごとに信号を送って、結果を replies へ返す
pub async fn serve(bytes: &[u8], reader: &mut SendReader<MAX_DURATIONS>, transmitter: &SharedTransmitter, replies: &Queue) {
    for &byte in bytes {
        let reply = match reader.push(byte) {
            Some(Ok(durations_us)) => match transmitter.lock().await.transmit(durations_us).await {
                Ok(()) => Line::Sent(durations_us.len()),
                Err(_) => Line::SendError,
            },
            Some(Err(InvalidSend)) => Line::InvalidSend,
            None => continue,
        };
        let _ = replies.push(&reply);
    }
}
