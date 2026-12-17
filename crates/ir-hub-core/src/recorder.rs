/// 信号の終わりとみなすスペースの長さ。
/// エアコンのフレームの間のギャップは、知られている範囲で最長が約 35 ms（ダイキン）なので、それより長くする
pub const SIGNAL_END_US: u64 = 50_000;

/// 受信モジュールの出力。マークは搬送波を受けている間（出力は Low）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Mark,
    Space,
}

/// 出力の変化。level は変化した後のレベル
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub at_us: u64,
    pub level: Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recording<'a> {
    /// µs の長さ。マーク、スペース、…、マークの順
    Complete(&'a [u32]),
    /// 信号が容量を超えた
    Overflow,
}

/// since_us はいまのレベルになった時刻
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// 信号の始まりを待っている
    Idle,
    Mark { since_us: u64 },
    Space { since_us: u64 },
}

/// N は、1 つの信号で記録できるマークとスペースの数の上限
pub struct Recorder<const N: usize> {
    state: State,
    durations_us: [u32; N],
    /// 信号が始まってからの、マークとスペースの数。N を超えた分は durations_us に残らない
    len: usize,
}

impl<const N: usize> Recorder<N> {
    pub const fn new() -> Self {
        Recorder { state: State::Idle, durations_us: [0; N], len: 0 }
    }

    /// 出力の変化を渡す。前の信号が終わっていれば、その記録を返す
    pub fn edge(&mut self, edge: Edge) -> Option<Recording<'_>> {
        let now_us = edge.at_us;
        match (self.state, edge.level) {
            (State::Idle, Level::Mark) => {
                self.state = State::Mark { since_us: now_us };
                None
            }
            (State::Mark { since_us }, Level::Space) => {
                self.state = State::Space { since_us: now_us };
                self.push(now_us.saturating_sub(since_us));
                None
            }
            (State::Space { since_us }, Level::Mark) => {
                let space_us = now_us.saturating_sub(since_us);
                self.state = State::Mark { since_us: now_us };
                if space_us >= SIGNAL_END_US {
                    return Some(self.take());
                }
                self.push(space_us);
                None
            }
            (State::Idle | State::Space { .. }, Level::Space) | (State::Mark { .. }, Level::Mark) => None,
        }
    }

    /// 時刻だけを知らせる。信号が終わっていれば、その記録を返す
    pub fn idle(&mut self, now_us: u64) -> Option<Recording<'_>> {
        match self.state {
            State::Space { since_us } if now_us.saturating_sub(since_us) >= SIGNAL_END_US => {
                self.state = State::Idle;
                Some(self.take())
            }
            State::Idle | State::Mark { .. } | State::Space { .. } => None,
        }
    }

    /// 2 つの変化が同じ時刻なら、長さを 1 µs とする（R5）
    fn push(&mut self, us: u64) {
        if let Some(slot) = self.durations_us.get_mut(self.len) {
            *slot = u32::try_from(us).unwrap_or(u32::MAX).max(1);
        }
        self.len = self.len.saturating_add(1);
    }

    fn take(&mut self) -> Recording<'_> {
        let len = core::mem::take(&mut self.len);
        self.durations_us.get(..len).map_or(Recording::Overflow, Recording::Complete)
    }
}

impl<const N: usize> Default for Recorder<N> {
    fn default() -> Self {
        Recorder::new()
    }
}

#[cfg(kani)]
mod proofs;
