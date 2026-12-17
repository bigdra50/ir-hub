use std::collections::VecDeque;

use crate::{HubId, SendableSignal};

/// 覚えておく信号の数
pub const CAPACITY: usize = 50;

/// これより短い信号は、ノイズか、押し続けたときの繰り返しの信号として除く
pub const MIN_DURATIONS: usize = 11;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    /// 受けた時刻（UNIX 時刻のミリ秒）。重なるときは、直前の番号 + 1
    pub id: u64,
    pub hub: HubId,
    pub signal: SendableSignal,
}

/// ハブが受けた信号の、新しいもの
#[derive(Default)]
pub struct ReceivedLog {
    /// 古い順
    entries: VecDeque<Received>,
}

impl ReceivedLog {
    /// 付けた番号を返す。短い信号は加えずに None
    pub fn push(&mut self, now_ms: u64, hub: HubId, signal: SendableSignal) -> Option<u64> {
        if signal.durations_us().len() < MIN_DURATIONS {
            return None;
        }
        // CAPACITY は 1 以上なので、一度加えれば直前の番号は必ず残っている
        let id = self.entries.back().map_or(now_ms, |last| now_ms.max(last.id + 1));
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(Received { id, hub, signal });
        Some(id)
    }

    pub fn after(&self, id: u64) -> impl Iterator<Item = &Received> {
        self.entries.iter().filter(move |received| received.id > id)
    }

    pub fn get(&self, id: u64) -> Option<&Received> {
        self.entries.iter().find(|received| received.id == id)
    }

    /// 同じ信号の、ほかの番号
    pub fn same_as(&self, received: &Received) -> Vec<u64> {
        self.entries.iter().filter(|other| other.id != received.id && other.signal.is_same(&received.signal)).map(|other| other.id).collect()
    }
}
