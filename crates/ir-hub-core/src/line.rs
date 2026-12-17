use core::fmt;

use crate::{Climate, Recording};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorError {
    /// I2C の通信の失敗（応答が無いなど）
    Bus,
    Crc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// `ir 3400 1700 425`。µs の長さ。マークから始まる
    Ir(&'a [u32]),
    /// `ir-overflow`
    IrOverflow,
    /// `ir-lost 3`。記録に渡せなかった変化の数
    IrLost(u32),
    /// `env 23.45 48.07`。温度（℃）と相対湿度（%）
    Env(Climate),
    /// `env-error bus` か `env-error crc`
    EnvError(SensorError),
    /// `sent 531`。送り終えた信号の、マークとスペースの数
    Sent(usize),
    /// `send-error`。赤外線の送信が途中で切れた
    SendError,
    /// `invalid-send`。受け取った行を信号として読めない
    InvalidSend,
}

impl fmt::Display for Line<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Line::Ir(durations_us) => {
                write!(f, "ir")?;
                durations_us.iter().try_for_each(|us| write!(f, " {us}"))
            }
            Line::IrOverflow => write!(f, "ir-overflow"),
            Line::IrLost(count) => write!(f, "ir-lost {count}"),
            Line::Env(Climate { centi_celsius, centi_percent }) => {
                let sign = if centi_celsius < 0 { "-" } else { "" };
                let celsius = centi_celsius.unsigned_abs();
                write!(f, "env {sign}{}.{:02} {}.{:02}", celsius / 100, celsius % 100, centi_percent / 100, centi_percent % 100)
            }
            Line::EnvError(SensorError::Bus) => write!(f, "env-error bus"),
            Line::EnvError(SensorError::Crc) => write!(f, "env-error crc"),
            Line::Sent(count) => write!(f, "sent {count}"),
            Line::SendError => write!(f, "send-error"),
            Line::InvalidSend => write!(f, "invalid-send"),
        }
    }
}

impl<'a> From<Recording<'a>> for Line<'a> {
    fn from(recording: Recording<'a>) -> Line<'a> {
        match recording {
            Recording::Complete(durations_us) => Line::Ir(durations_us),
            Recording::Overflow => Line::IrOverflow,
        }
    }
}
