//! テストで使う値の作り方
#![allow(dead_code)] // テストのファイルごとに使うものが違う
use ir_hub_core::MAX_SEND_US;
use ir_hub_server::*;
use proptest::prelude::*;

pub const ID: HubId = HubId([2, 0, 0, 0, 0, 1]);

pub fn signal(durations_us: &[u16]) -> SendableSignal {
    SendableSignal::try_from(durations_us.to_vec()).unwrap()
}

/// MIN_DURATIONS 個以上の、first で始まる信号
pub fn long_signal(first: u16) -> SendableSignal {
    let mut durations_us = vec![400; MIN_DURATIONS | 1];
    durations_us[0] = first;
    signal(&durations_us)
}

/// ハブがこの信号を受けたときの行
pub fn ir_line(signal: &SendableSignal) -> String {
    let us: Vec<u32> = signal.durations_us().iter().map(|&us| us.into()).collect();
    ir_hub_core::Line::Ir(&us).to_string()
}

pub fn any_signal() -> impl Strategy<Value = SendableSignal> {
    (0usize..40).prop_flat_map(|half| prop::collection::vec(1..=MAX_SEND_US, 2 * half + 1)).prop_map(|us| us.try_into().unwrap())
}

pub fn name(text: &str) -> Name {
    text.parse().unwrap()
}

/// 重なりが起こるように、名前の種類を少なくする
pub fn any_name() -> impl Strategy<Value = Name> {
    prop::sample::select(vec!["照明", "TV", "a/b", "点灯 2", "%2F"]).prop_map(name)
}

pub fn any_remotes() -> impl Strategy<Value = Remotes> {
    prop::collection::vec((any_name(), any_name(), any_signal()), 0..12)
        .prop_map(|puts| puts.into_iter().fold(Remotes::default(), |remotes, (remote, button, signal)| remotes.put(&remote, &button, signal)))
}

/// (リモコン、ボタン、信号) を並び順に
pub fn flatten(remotes: &Remotes) -> Vec<(Name, Name, SendableSignal)> {
    remotes.iter().flat_map(|remote| remote.buttons().iter().map(|button| (remote.name().clone(), button.name().clone(), button.signal().clone()))).collect()
}
