use std::fmt;
use std::str::FromStr;

use ir_hub_core::Climate;
use serde::{Deserialize, Serialize};

use crate::SendableSignal;

/// ハブの MAC アドレス。文字列では 16 進の 12 桁
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HubId(pub [u8; 6]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidHubId;

/// ハブから届いた行のうち、サーバーが使うもの
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Hub(HubId),
    Received(SendableSignal),
    Climate(Climate),
    ClimateError,
    Rssi(i8),
    Reply(Reply),
}

/// send の行への返事
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// 送り終えた。送ったマークとスペースの数
    Sent(usize),
    Interrupted,
    Rejected,
}

impl Event {
    /// line は改行を含まない
    pub fn parse(line: &str) -> Option<Event> {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        match head {
            "hub" => rest.parse().ok().map(Event::Hub),
            "ir" => {
                let durations_us: Result<Vec<u16>, _> = rest.split(' ').map(str::parse).collect();
                durations_us.ok()?.try_into().ok().map(Event::Received)
            }
            "env" => {
                let (celsius, percent) = rest.split_once(' ')?;
                let climate = Climate { centi_celsius: centi(celsius)?.try_into().ok()?, centi_percent: centi(percent)?.try_into().ok()? };
                Some(Event::Climate(climate))
            }
            "env-error" => Some(Event::ClimateError),
            "rssi" => rest.parse().ok().map(Event::Rssi),
            "sent" => rest.parse().ok().map(|count| Event::Reply(Reply::Sent(count))),
            "send-error" => Some(Event::Reply(Reply::Interrupted)),
            "invalid-send" => Some(Event::Reply(Reply::Rejected)),
            _ => None,
        }
    }
}

/// 小数 2 桁の数の 100 倍
fn centi(text: &str) -> Option<i64> {
    let (sign, digits) = text.strip_prefix('-').map_or((1, text), |digits| (-1, digits));
    let (whole, fraction) = digits.split_once('.')?;
    let is_digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !is_digits(whole) || !is_digits(fraction) || fraction.len() != 2 {
        return None;
    }
    let (whole, fraction): (u32, u32) = (whole.parse().ok()?, fraction.parse().ok()?);
    Some(sign * (i64::from(whole) * 100 + i64::from(fraction)))
}

impl fmt::Display for HubId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl FromStr for HubId {
    type Err = InvalidHubId;

    fn from_str(text: &str) -> Result<HubId, InvalidHubId> {
        if text.len() != 12 || !text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(InvalidHubId);
        }
        let mut mac = [0; 6];
        for (byte, at) in mac.iter_mut().zip((0..).step_by(2)) {
            *byte = u8::from_str_radix(&text[at..at + 2], 16).map_err(|_| InvalidHubId)?;
        }
        Ok(HubId(mac))
    }
}

impl TryFrom<String> for HubId {
    type Error = InvalidHubId;

    fn try_from(text: String) -> Result<HubId, InvalidHubId> {
        text.parse()
    }
}

impl From<HubId> for String {
    fn from(id: HubId) -> String {
        id.to_string()
    }
}

impl fmt::Display for InvalidHubId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ハブの番号は、16 進の小文字の 12 桁")
    }
}
