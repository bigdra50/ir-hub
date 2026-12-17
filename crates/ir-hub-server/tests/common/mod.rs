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
