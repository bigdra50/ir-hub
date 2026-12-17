use core::fmt;

use crate::{Climate, Recording};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorError {
    /// I2C の通信の失敗（応答が無いなど）
    Bus,
    Crc,
}

/// ネットワークのつながり具合
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Down,
    /// Wi-Fi につながり、IP アドレスを得た
    Wifi,
    /// サーバーにつながった
    Server,
}

/// つなげなかった理由
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkError {
    AccessPointNotFound,
    /// パスワードの違いなど
    Auth,
    /// そのほかの Wi-Fi の失敗
    Wifi,
    /// IP アドレスを得られない
    Dhcp,
    /// 名前からサーバーの IP アドレスを得られない
    ServerNotFound,
    Server,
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
    /// `hub 020000abcdef`。ハブの MAC アドレス。サーバーにつながったら最初に送る
    Hub([u8; 6]),
    /// `link down`、`link wifi`、`link server`
    Link(Link),
    /// `link-error auth`
    LinkError(LinkError),
    /// `rssi -52`。Wi-Fi の受信の強さ
    Rssi { dbm: i8 },
}

impl Line<'_> {
    /// 改行を含まないバイト数
    #[allow(clippy::len_without_is_empty)] // 空の行は無い
    pub fn len(&self) -> usize {
        struct Counter(usize);
        impl fmt::Write for Counter {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0 += s.len();
                Ok(())
            }
        }
        let mut counter = Counter(0);
        // Counter は失敗しない
        let _ = fmt::write(&mut counter, format_args!("{self}"));
        counter.0
    }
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
            Line::Hub(mac) => {
                write!(f, "hub ")?;
                mac.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
            }
            Line::Link(Link::Down) => write!(f, "link down"),
            Line::Link(Link::Wifi) => write!(f, "link wifi"),
            Line::Link(Link::Server) => write!(f, "link server"),
            Line::LinkError(LinkError::AccessPointNotFound) => write!(f, "link-error ap-not-found"),
            Line::LinkError(LinkError::Auth) => write!(f, "link-error auth"),
            Line::LinkError(LinkError::Wifi) => write!(f, "link-error wifi"),
            Line::LinkError(LinkError::Dhcp) => write!(f, "link-error dhcp"),
            Line::LinkError(LinkError::ServerNotFound) => write!(f, "link-error server-not-found"),
            Line::LinkError(LinkError::Server) => write!(f, "link-error server"),
            Line::Rssi { dbm } => write!(f, "rssi {dbm}"),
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
