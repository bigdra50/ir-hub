use std::fmt;

use serde::{Deserialize, Serialize};

/// リモコンで動かす機器の種類。増やすときは、ALL と functions に加える
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appliance {
    Light,
    Tv,
    /// 信号を組み立てられない機種のエアコン
    Aircon,
    Fan,
    Audio,
    Other,
}

/// 種類ごとに決まった働きのボタン
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Function {
    On,
    Off,
    /// 入と切を切り替える、1 つのボタン
    Power,
    /// 全灯
    Full,
    /// 常夜灯
    Night,
    Brighter,
    Dimmer,
    /// 白い色へ
    Cooler,
    /// 暖かい色へ
    Warmer,
    TemperatureUp,
    TemperatureDown,
    Heat,
    Cool,
    Dry,
    SpeedUp,
    SpeedDown,
    Swing,
    Timer,
    VolumeUp,
    VolumeDown,
    Mute,
    ChannelUp,
    ChannelDown,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Digit10,
    Digit11,
    Digit12,
    Input,
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Rewind,
    FastForward,
}

impl Appliance {
    pub const ALL: [Appliance; 6] = [Appliance::Light, Appliance::Tv, Appliance::Aircon, Appliance::Fan, Appliance::Audio, Appliance::Other];

    /// 登録する順。1 つ以上で、重ならない
    pub const fn functions(self) -> &'static [Function] {
        use Function::*;
        match self {
            Appliance::Light => &[On, Off, Power, Full, Night, Brighter, Dimmer, Cooler, Warmer],
            Appliance::Tv => &[
                Power, VolumeUp, VolumeDown, Mute, ChannelUp, ChannelDown, Input, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit10, Digit11,
                Digit12, Up, Down, Left, Right, Ok, Back, Home, Menu,
            ],
            Appliance::Aircon => &[On, Off, Power, TemperatureUp, TemperatureDown, Heat, Cool, Dry],
            Appliance::Fan => &[On, Off, Power, SpeedUp, SpeedDown, Swing, Timer],
            Appliance::Audio => &[Power, VolumeUp, VolumeDown, Mute, Play, Pause, Stop, Previous, Next, Rewind, FastForward, Input],
            Appliance::Other => &[On, Off, Power],
        }
    }

    pub fn has(self, function: Function) -> bool {
        self.functions().contains(&function)
    }
}

/// JSON と同じ名前
impl fmt::Display for Appliance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// JSON と同じ名前
impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}
