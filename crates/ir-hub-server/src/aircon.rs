use std::fmt;

use ir::nocria::{self, AutoOffset, Clock, Command, Dry, Operation, Setpoint};
use serde::{Deserialize, Serialize};

use crate::SendableSignal;

/// 信号を組み立てられる機種。増やすときは、ALL、name、modes、signal に加える
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Model {
    #[serde(rename = "fujitsu-ar-rld1j")]
    FujitsuArRld1j,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Heat,
    Cool,
    Dry,
    /// ひかえめ除湿
    DryMild,
    Auto,
    Fan,
}

/// 風量。JSON では `"auto"` か、弱い順の `"1"`、`"2"`…
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Fan {
    Auto,
    Speed(u8),
}

/// 0.1 ℃ を単位とする温度。JSON では ℃ の数
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Celsius(i16);

/// 機種の、1 つの運転で選べる設定
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ModeSpec {
    pub mode: Mode,
    /// 温度を選べない運転では None
    pub temperature: Option<TemperatureSpec>,
    /// 風量を選べない運転では空。先頭が初めの値
    pub fans: &'static [Fan],
}

/// min と max を含む
#[derive(Clone, Copy, Debug, Serialize)]
pub struct TemperatureSpec {
    pub kind: TemperatureKind,
    pub min: Celsius,
    pub max: Celsius,
    pub step: Celsius,
    pub initial: Celsius,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TemperatureKind {
    Setpoint,
    /// エアコンが決める温度からのずらし
    Offset,
}

/// 運転の設定。選べない項目は None で、JSON では書かない
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<Celsius>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<Fan>,
}

/// 1 回に送る設定
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "power", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Setting {
    On(Run),
    // serde は、単位のバリアントでは余分な項目を断らない
    Off {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sent {
    /// UNIX 時刻のミリ秒
    pub at: u64,
    pub setting: Setting,
}

/// 赤外線は一方向で、エアコンの今の状態は分からない。覚えるのは、ハブから送った設定だけ
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AirconFile")]
pub struct Aircon {
    model: Model,
    runs: Vec<Run>,
    last: Option<Sent>,
}

/// M4 を確かめる前の Aircon
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AirconFile {
    model: Model,
    runs: Vec<Run>,
    last: Option<Sent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidFan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidCelsius;

impl Mode {
    pub const ALL: [Mode; 6] = [Mode::Heat, Mode::Cool, Mode::Dry, Mode::DryMild, Mode::Auto, Mode::Fan];
}

const NOCRIA_FANS: &[Fan] = &[Fan::Auto, Fan::Speed(1), Fan::Speed(2), Fan::Speed(3), Fan::Speed(4)];

const NOCRIA_MODES: &[ModeSpec] = &[
    ModeSpec { mode: Mode::Heat, temperature: Some(setpoint(160, 220)), fans: NOCRIA_FANS },
    ModeSpec { mode: Mode::Cool, temperature: Some(setpoint(160, 270)), fans: NOCRIA_FANS },
    ModeSpec { mode: Mode::Dry, temperature: Some(setpoint(180, 260)), fans: &[] },
    ModeSpec { mode: Mode::DryMild, temperature: Some(setpoint(180, 260)), fans: &[] },
    ModeSpec {
        mode: Mode::Auto,
        temperature: Some(TemperatureSpec { kind: TemperatureKind::Offset, min: Celsius(-20), max: Celsius(20), step: Celsius(5), initial: Celsius(0) }),
        fans: NOCRIA_FANS,
    },
    ModeSpec { mode: Mode::Fan, temperature: None, fans: NOCRIA_FANS },
];

/// 30 ℃ まで、0.5 ℃ 刻み
const fn setpoint(min: i16, initial: i16) -> TemperatureSpec {
    TemperatureSpec { kind: TemperatureKind::Setpoint, min: Celsius(min), max: Celsius(300), step: Celsius(5), initial: Celsius(initial) }
}

impl Model {
    pub const ALL: [Model; 1] = [Model::FujitsuArRld1j];

    pub fn name(self) -> &'static str {
        match self {
            Model::FujitsuArRld1j => "富士通ゼネラル nocria（リモコン AR-RLD1J）",
        }
    }

    /// 1 つ以上。同じ運転は重ならない
    pub fn modes(self) -> &'static [ModeSpec] {
        match self {
            Model::FujitsuArRld1j => NOCRIA_MODES,
        }
    }

    pub fn accepts(self, run: &Run) -> bool {
        self.modes().iter().any(|spec| spec.accepts(run))
    }

    /// 送れない設定なら None。clock は、時計を信号に入れる機種だけが使う
    pub fn signal(self, setting: &Setting, clock: Clock) -> Option<SendableSignal> {
        let signal = match (self, setting) {
            (Model::FujitsuArRld1j, Setting::Off {}) => Command::Stop.frame().signal(),
            (Model::FujitsuArRld1j, Setting::On(run)) => Command::Run(nocria::Run { operation: nocria_operation(run)?, clock }).frame().signal(),
        };
        SendableSignal::try_from(&signal).ok()
    }
}

impl ModeSpec {
    pub fn initial(&self) -> Run {
        Run { mode: self.mode, temperature: self.temperature.map(|t| t.initial), fan: self.fans.first().copied() }
    }

    fn accepts(&self, run: &Run) -> bool {
        let temperature = match (&self.temperature, run.temperature) {
            (None, None) => true,
            (Some(spec), Some(t)) => (spec.min..=spec.max).contains(&t) && (t.0 - spec.min.0) % spec.step.0 == 0,
            _ => false,
        };
        let fan = match run.fan {
            None => self.fans.is_empty(),
            Some(fan) => self.fans.contains(&fan),
        };
        self.mode == run.mode && temperature && fan
    }
}

fn nocria_operation(run: &Run) -> Option<Operation> {
    Some(match (run.mode, run.temperature, run.fan) {
        (Mode::Heat, Some(t), Some(fan)) => Operation::Heat(nocria_setpoint(t)?, nocria_fan(fan)?),
        (Mode::Cool, Some(t), Some(fan)) => Operation::Cool(nocria_setpoint(t)?, nocria_fan(fan)?),
        (Mode::Dry, Some(t), None) => Operation::Dry(Dry::Normal, nocria_setpoint(t)?),
        (Mode::DryMild, Some(t), None) => Operation::Dry(Dry::Mild, nocria_setpoint(t)?),
        (Mode::Auto, Some(t), Some(fan)) => Operation::Auto(AutoOffset::from_half_celsius(t.half_celsius()?.try_into().ok()?)?, nocria_fan(fan)?),
        (Mode::Fan, None, Some(fan)) => Operation::Fan(nocria_fan(fan)?),
        _ => return None,
    })
}

fn nocria_setpoint<const MIN: u8>(temperature: Celsius) -> Option<Setpoint<MIN>> {
    Setpoint::from_half_celsius(temperature.half_celsius()?.try_into().ok()?)
}

fn nocria_fan(fan: Fan) -> Option<nocria::Fan> {
    Some(match fan {
        Fan::Auto => nocria::Fan::Auto,
        Fan::Speed(1) => nocria::Fan::Speed1,
        Fan::Speed(2) => nocria::Fan::Speed2,
        Fan::Speed(3) => nocria::Fan::Speed3,
        Fan::Speed(4) => nocria::Fan::Speed4,
        Fan::Speed(_) => return None,
    })
}

impl Aircon {
    pub fn new(model: Model) -> Aircon {
        Aircon { model, runs: Vec::new(), last: None }
    }

    pub fn model(&self) -> Model {
        self.model
    }

    /// 運転ごとに最後に送った設定。新しい順
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn last(&self) -> Option<Sent> {
        self.last
    }

    /// setting は、この機種で送れるもの
    pub fn record(&mut self, at: u64, setting: Setting) {
        if let Setting::On(run) = setting {
            debug_assert!(self.model.accepts(&run));
            self.runs.retain(|r| r.mode != run.mode);
            self.runs.insert(0, run);
        }
        self.last = Some(Sent { at, setting });
    }
}

impl TryFrom<AirconFile> for Aircon {
    type Error = &'static str;

    fn try_from(AirconFile { model, runs, last }: AirconFile) -> Result<Aircon, &'static str> {
        if !runs.iter().all(|run| model.accepts(run)) {
            return Err("機種で送れない設定がある");
        }
        if runs.iter().enumerate().any(|(i, run)| runs[..i].iter().any(|r| r.mode == run.mode)) {
            return Err("同じ運転の設定が 2 つある");
        }
        if let Some(Sent { setting: Setting::On(run), .. }) = last {
            if runs.first() != Some(&run) {
                return Err("runs が最後に送った設定で始まらない");
            }
        }
        Ok(Aircon { model, runs, last })
    }
}

impl Celsius {
    pub const fn from_tenths(tenths: i16) -> Celsius {
        Celsius(tenths)
    }

    pub const fn tenths(self) -> i16 {
        self.0
    }

    /// 0.5 ℃ を 1 とする値。0.5 ℃ の倍数でなければ None
    fn half_celsius(self) -> Option<i16> {
        (self.0 % 5 == 0).then_some(self.0 / 5)
    }
}

impl From<Celsius> for f64 {
    fn from(celsius: Celsius) -> f64 {
        f64::from(celsius.0) / 10.0
    }
}

impl TryFrom<f64> for Celsius {
    type Error = InvalidCelsius;

    fn try_from(celsius: f64) -> Result<Celsius, InvalidCelsius> {
        // 範囲の外は端の値になり、次の比較で違いが出る
        let tenths = Celsius((celsius * 10.0).round() as i16);
        (f64::from(tenths) == celsius).then_some(tenths).ok_or(InvalidCelsius)
    }
}

impl From<Fan> for String {
    fn from(fan: Fan) -> String {
        match fan {
            Fan::Auto => "auto".into(),
            Fan::Speed(speed) => speed.to_string(),
        }
    }
}

impl TryFrom<String> for Fan {
    type Error = InvalidFan;

    fn try_from(text: String) -> Result<Fan, InvalidFan> {
        let fan = if text == "auto" { Fan::Auto } else { Fan::Speed(text.parse().map_err(|_| InvalidFan)?) };
        // "01" や "+1" を断る
        (String::from(fan) == text).then_some(fan).ok_or(InvalidFan)
    }
}

impl fmt::Display for InvalidFan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("風量は auto か、1 から始まる段階")
    }
}

impl fmt::Display for InvalidCelsius {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("温度は 0.1 ℃ 刻み")
    }
}

#[cfg(kani)]
mod proofs;
