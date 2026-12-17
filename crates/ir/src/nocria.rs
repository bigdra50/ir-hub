//! 富士通 nocria（リモコン AR-RLD1J）の信号の組み立て。
//! バイトの意味は、このリモコンの信号と画面の表示を比べて決めた。番号は 0 始まりで、各バイトは下位ビットから送る
//!
//! 運転の信号（33 バイト）
//!   0〜7    14 63 10 10 10 FE 1A 42。1A は 7 バイト目から後の長さ（26）
//!   8       ビット 0 は運転の開始、ビット 2〜7 は温度（(℃ − 8) × 2）。自動では 62、送風では 63
//!   9       運転モード（0 自動、1 冷房、3 送風、4 暖房、5 除湿）
//!   10      風量（0 自動、1、3、6、8 が画面の 1、2、3、4）。除湿では 0
//!   14      自動運転の温度のずらし（0.1 ℃ 単位の符号付き。0 は画面の「標準」）。ほかの運転では FE
//!   18      押したボタン（1 冷房、2 暖房、3 除湿、4 自動、5 送風、7 温度、1E 風量）
//!   19、20  リモコンの時計の時と分
//!   21      除湿の種類（40 除湿、60 ひかえめ除湿）。ほかの運転では 40 を送る
//!   32      7 バイト目からの和を 256 の倍数にする値
//!   ほかのバイトは、記録した信号ですべて同じだったので、その値を送る
//! 停止の信号（7 バイト）は 14 63 10 10 10 02 FD
//!
//! 性質
//!   N1  冷房、暖房、除湿、自動、送風、停止のボタンの信号と、同じバイト列になる
//!   N2  運転の信号は 33 バイトで、7 バイト目からの和は 256 の倍数
//!   N3  違う Run の信号は違う
//!   N4  signal を infer_timing と decode で読むと、元のバイト列に戻る
//!   N5  Command の Display の文字列を FromStr で読むと、元の Command に戻る
//!   N6  FromStr が読める文字列は、その Command の Display の文字列だけ
//!   N7  Run の文字列は、Operation の文字列、空白、時計。Operation も N5 と N6 を満たす
//!
//! 命令の文字列（風量は auto か 1〜4、時計は 24 時間の 2 桁ずつ）
//!   `cool 26.0 auto 05:06`、`heat 21.5 4 23:17`、`fan 1 00:00`、`stop`
//!   `auto +0.5 4 23:17`、`auto 0.0 auto 23:17`（自動。数は温度のずらし）
//!   `dry 26.0 23:17`、`dry-mild 26.0 23:17`（除湿、ひかえめ除湿）
//!
//! 前提
//!   記録と照合したのは、除湿は 26.0 ℃、自動のずらしは −2.0、−0.5、0、+0.5 の信号だけ。ほかの値は同じ規則で送る

use std::fmt;
use std::str::FromStr;

use crate::{from_bytes, BitOrder, Signal};

const RUN_LEN: usize = 33;

/// 記録した信号の長さの単位（µs）。リーダーは 8T と 4T、ビットのマークは T、スペースは 0 が T、1 が 3T
const T_US: u32 = 408;

/// 温度を持たない運転の、温度の欄の値
const AUTO_TEMPERATURE: u8 = 62;
const FAN_TEMPERATURE: u8 = 63;

/// 自動でない運転の、ずらしの欄の値
const NO_OFFSET: u8 = 0xFE;

/// 冷房と暖房の設定温度。16〜30 ℃
pub type Temperature = Setpoint<32>;

/// 除湿の設定温度。18〜30 ℃
pub type DryTemperature = Setpoint<36>;

/// 0.5 ℃ 刻みの設定温度。MIN は下限で、0.5 ℃ を 1 とする値
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setpoint<const MIN: u8> {
    half_celsius: u8,
}

impl<const MIN: u8> Setpoint<MIN> {
    pub const MIN_HALF_CELSIUS: u8 = MIN;
    pub const MAX_HALF_CELSIUS: u8 = 60;

    /// 0.5 ℃ を 1 とする値。範囲の外なら None
    pub fn from_half_celsius(half_celsius: u8) -> Option<Self> {
        (Self::MIN_HALF_CELSIUS..=Self::MAX_HALF_CELSIUS).contains(&half_celsius).then_some(Setpoint { half_celsius })
    }

    fn code(self) -> u8 {
        self.half_celsius - 16
    }
}

/// 自動運転の温度のずらし。0.5 ℃ 刻みで −2.0〜+2.0 ℃
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoOffset {
    half_celsius: i8,
}

impl AutoOffset {
    pub const MIN_HALF_CELSIUS: i8 = -4;
    pub const MAX_HALF_CELSIUS: i8 = 4;

    /// 0.5 ℃ を 1 とする値。範囲の外なら None
    pub fn from_half_celsius(half_celsius: i8) -> Option<AutoOffset> {
        (Self::MIN_HALF_CELSIUS..=Self::MAX_HALF_CELSIUS).contains(&half_celsius).then_some(AutoOffset { half_celsius })
    }
}

/// 信号に入れる時計
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    hour: u8,
    minute: u8,
}

impl Clock {
    /// 0:00〜23:59 の外なら None
    pub fn new(hour: u8, minute: u8) -> Option<Clock> {
        (hour < 24 && minute < 60).then_some(Clock { hour, minute })
    }
}

/// 除湿は風量を選べない
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Cool(Temperature, Fan),
    Heat(Temperature, Fan),
    Fan(Fan),
    Auto(AutoOffset, Fan),
    Dry(Dry, DryTemperature),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dry {
    Normal,
    /// ひかえめ除湿
    Mild,
}

/// Speed1 が最も弱い
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fan {
    Auto,
    Speed1,
    Speed2,
    Speed3,
    Speed4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub operation: Operation,
    pub clock: Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Run(Run),
    Stop,
}

/// 1 回に送るバイト列
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Run([u8; RUN_LEN]),
    Stop([u8; 7]),
}

impl Command {
    pub fn frame(&self) -> Frame {
        match self {
            Command::Run(run) => Frame::Run(run.bytes()),
            Command::Stop => Frame::Stop([0x14, 0x63, 0x10, 0x10, 0x10, 0x02, 0xFD]),
        }
    }
}

impl Run {
    fn bytes(&self) -> [u8; RUN_LEN] {
        let (mode, button) = match self.operation {
            Operation::Auto(..) => (0, 4),
            Operation::Cool(..) => (1, 1),
            Operation::Fan(_) => (3, 5),
            Operation::Heat(..) => (4, 2),
            Operation::Dry(..) => (5, 3),
        };
        let temperature = match self.operation {
            Operation::Cool(t, _) | Operation::Heat(t, _) => t.code(),
            Operation::Dry(_, t) => t.code(),
            Operation::Auto(..) => AUTO_TEMPERATURE,
            Operation::Fan(_) => FAN_TEMPERATURE,
        };
        let fan = match self.operation {
            Operation::Cool(_, fan) | Operation::Heat(_, fan) | Operation::Fan(fan) | Operation::Auto(_, fan) => fan.code(),
            Operation::Dry(..) => Fan::Auto.code(),
        };
        let offset = match self.operation {
            Operation::Auto(offset, _) => (offset.half_celsius * 5) as u8,
            _ => NO_OFFSET,
        };
        let dry = match self.operation {
            Operation::Dry(Dry::Mild, _) => 0x60,
            _ => 0x40,
        };
        let Clock { hour, minute } = self.clock;
        let mut bytes = [
            0x14, 0x63, 0x10, 0x10, 0x10, 0xFE, 0x1A, 0x42, // 0〜7
            temperature << 2 | 1, mode, fan, 0x00, 0x00, 0x00, offset, 0x12, // 8〜15
            0x06, 0x00, button, hour, minute, dry, 0x10, 0x24, // 16〜23
            0x00, 0x00, 0x00, 0x00, 0xFF, 0x0F, 0x0F, 0x80, // 24〜31
            0x00, // 32
        ];
        let sum = bytes[7..].iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte));
        bytes[RUN_LEN - 1] = sum.wrapping_neg();
        bytes
    }
}

impl Fan {
    fn code(self) -> u8 {
        match self {
            Fan::Auto => 0,
            Fan::Speed1 => 1,
            Fan::Speed2 => 3,
            Fan::Speed3 => 6,
            Fan::Speed4 => 8,
        }
    }
}

impl Frame {
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Frame::Run(bytes) => bytes,
            Frame::Stop(bytes) => bytes,
        }
    }

    pub fn signal(&self) -> Signal {
        let bits = from_bytes(self.as_bytes(), BitOrder::LsbFirst);
        let body = bits.into_iter().flat_map(|bit| [T_US, if bit { 3 * T_US } else { T_US }]);
        // リーダー 2 個、ビットごとに 2 個、終端のマーク 1 個なので奇数
        Signal::from_valid([8 * T_US, 4 * T_US].into_iter().chain(body).chain([T_US]).collect())
    }
}

/// 命令か運転の文字列として読めない
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidCommand;

impl FromStr for Command {
    type Err = InvalidCommand;

    fn from_str(text: &str) -> Result<Command, InvalidCommand> {
        if text == "stop" {
            return Ok(Command::Stop);
        }
        let (operation, clock) = text.rsplit_once(' ').ok_or(InvalidCommand)?;
        Ok(Command::Run(Run { operation: operation.parse()?, clock: parse_clock(clock).ok_or(InvalidCommand)? }))
    }
}

impl FromStr for Operation {
    type Err = InvalidCommand;

    fn from_str(text: &str) -> Result<Operation, InvalidCommand> {
        parse_operation(text).ok_or(InvalidCommand)
    }
}

fn parse_operation(text: &str) -> Option<Operation> {
    let words: Vec<&str> = text.split(' ').collect();
    Some(match words[..] {
        ["cool", temperature, fan] => Operation::Cool(parse_temperature(temperature)?, parse_fan(fan)?),
        ["heat", temperature, fan] => Operation::Heat(parse_temperature(temperature)?, parse_fan(fan)?),
        ["auto", offset, fan] => Operation::Auto(parse_offset(offset)?, parse_fan(fan)?),
        ["fan", fan] => Operation::Fan(parse_fan(fan)?),
        ["dry", temperature] => Operation::Dry(Dry::Normal, parse_temperature(temperature)?),
        ["dry-mild", temperature] => Operation::Dry(Dry::Mild, parse_temperature(temperature)?),
        _ => return None,
    })
}

fn parse_clock(text: &str) -> Option<Clock> {
    let (hour, minute) = text.split_once(':')?;
    Clock::new(two_digits(hour)?, two_digits(minute)?)
}

fn parse_offset(text: &str) -> Option<AutoOffset> {
    (AutoOffset::MIN_HALF_CELSIUS..=AutoOffset::MAX_HALF_CELSIUS)
        .filter_map(AutoOffset::from_half_celsius)
        .find(|offset| offset.to_string() == text)
}

fn parse_temperature<const MIN: u8>(text: &str) -> Option<Setpoint<MIN>> {
    let (celsius, half) = match text.split_once('.')? {
        (celsius, "0") => (celsius, 0),
        (celsius, "5") => (celsius, 1),
        _ => return None,
    };
    Setpoint::from_half_celsius(two_digits(celsius)? * 2 + half)
}

fn parse_fan(text: &str) -> Option<Fan> {
    Some(match text {
        "auto" => Fan::Auto,
        "1" => Fan::Speed1,
        "2" => Fan::Speed2,
        "3" => Fan::Speed3,
        "4" => Fan::Speed4,
        _ => return None,
    })
}

/// 0〜99
fn two_digits(text: &str) -> Option<u8> {
    match text.as_bytes() {
        [tens @ b'0'..=b'9', ones @ b'0'..=b'9'] => Some((tens - b'0') * 10 + (ones - b'0')),
        _ => None,
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::Run(Run { operation, clock }) => write!(f, "{operation} {:02}:{:02}", clock.hour, clock.minute),
            Command::Stop => write!(f, "stop"),
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operation::Cool(temperature, fan) => write!(f, "cool {temperature} {fan}"),
            Operation::Heat(temperature, fan) => write!(f, "heat {temperature} {fan}"),
            Operation::Auto(offset, fan) => write!(f, "auto {offset} {fan}"),
            Operation::Fan(fan) => write!(f, "fan {fan}"),
            Operation::Dry(Dry::Normal, temperature) => write!(f, "dry {temperature}"),
            Operation::Dry(Dry::Mild, temperature) => write!(f, "dry-mild {temperature}"),
        }
    }
}

impl fmt::Display for Fan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Fan::Auto => "auto",
            Fan::Speed1 => "1",
            Fan::Speed2 => "2",
            Fan::Speed3 => "3",
            Fan::Speed4 => "4",
        })
    }
}

impl fmt::Display for AutoOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = match self.half_celsius.signum() {
            -1 => "-",
            0 => "",
            _ => "+",
        };
        let half_celsius = self.half_celsius.unsigned_abs();
        write!(f, "{sign}{}.{}", half_celsius / 2, half_celsius % 2 * 5)
    }
}

impl<const MIN: u8> fmt::Display for Setpoint<MIN> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.half_celsius / 2, self.half_celsius % 2 * 5)
    }
}

#[cfg(kani)]
mod proofs;
