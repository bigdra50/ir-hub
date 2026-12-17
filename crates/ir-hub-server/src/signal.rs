use std::fmt;
use std::time::Duration;

use ir_hub_core::{MAX_DURATIONS, MAX_SEND_US};
use serde::{Deserialize, Serialize};

/// 同じ信号を 2 回受けたときの、長さの違いの上限（µs）。受信の誤差は 1 回につき 100 µs ほどある
const SAME_US: u16 = 200;

/// ハブが送れる信号（S1）。µs の長さが、マーク、スペース、マーク…の順に並ぶ
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<u16>", into = "Vec<u16>")]
pub struct SendableSignal(Vec<u16>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotSendable;

impl SendableSignal {
    pub fn durations_us(&self) -> &[u16] {
        &self.0
    }

    /// 送るのにかかる時間
    pub fn length(&self) -> Duration {
        Duration::from_micros(self.0.iter().map(|&us| u64::from(us)).sum())
    }

    /// 改行までを含む
    pub fn send_line(&self) -> String {
        let us: Vec<String> = self.0.iter().map(u16::to_string).collect();
        format!("send {}\n", us.join(" "))
    }

    pub fn is_same(&self, other: &SendableSignal) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(&a, &b)| is_close(a, b))
    }
}

fn is_close(a: u16, b: u16) -> bool {
    a.abs_diff(b) <= SAME_US.max(a.max(b) / 10)
}

impl TryFrom<Vec<u16>> for SendableSignal {
    type Error = NotSendable;

    fn try_from(durations_us: Vec<u16>) -> Result<Self, NotSendable> {
        let sendable = durations_us.len() % 2 == 1 && durations_us.len() <= MAX_DURATIONS && durations_us.iter().all(|us| (1..=MAX_SEND_US).contains(us));
        sendable.then_some(SendableSignal(durations_us)).ok_or(NotSendable)
    }
}

impl TryFrom<&ir::Signal> for SendableSignal {
    type Error = NotSendable;

    fn try_from(signal: &ir::Signal) -> Result<Self, NotSendable> {
        let durations_us: Result<Vec<u16>, _> = signal.durations_us().iter().map(|&us| us.try_into()).collect();
        durations_us.map_err(|_| NotSendable)?.try_into()
    }
}

impl From<SendableSignal> for Vec<u16> {
    fn from(signal: SendableSignal) -> Vec<u16> {
        signal.0
    }
}

impl fmt::Display for NotSendable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "信号は、1〜{MAX_SEND_US} µs の長さが {MAX_DURATIONS} 個以下の奇数個")
    }
}

#[cfg(kani)]
mod proofs;
