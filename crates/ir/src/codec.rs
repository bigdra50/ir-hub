use std::fmt;

use crate::signal::Signal;
use crate::timing::{above, within, Timing};

/// 送る順に並べたフレームの列（M1）。フレームはビットの列
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message(Vec<Vec<bool>>);

impl Message {
    /// フレームが無ければ None
    pub fn new(frames: Vec<Vec<bool>>) -> Option<Message> {
        if frames.is_empty() {
            None
        } else {
            Some(Message(frames))
        }
    }

    pub fn frames(&self) -> &[Vec<bool>] {
        &self.0
    }
}

/// フレームが 2 つ以上あるのに、タイミングにギャップが無い
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GapUnknown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeErrorKind {
    LeaderMark,
    LeaderSpace,
    BitMark,
    /// ビットのマークの後のスペースが、0、1、ギャップのどれでもない
    Space,
    /// リーダーのマークで信号が終わっている
    EndsAfterLeaderMark,
}

/// デコードできなかった位置（パルス列の添字）と、そこに期待したもの
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub index: usize,
    pub kind: DecodeErrorKind,
}

pub fn encode(message: &Message, timing: &Timing) -> Result<Signal, GapUnknown> {
    let mut out = Vec::new();
    for (k, frame) in message.frames().iter().enumerate() {
        if k > 0 {
            out.push(timing.gap_us.ok_or(GapUnknown)?);
        }
        out.extend([timing.leader_mark_us, timing.leader_space_us]);
        for &bit in frame {
            out.extend([timing.bit_mark_us, if bit { timing.one_space_us } else { timing.zero_space_us }]);
        }
        out.push(timing.bit_mark_us);
    }
    // T1 から各要素は 1 以上。長さ 4F − 1 + 2 × Σ nᵢ は奇数
    Ok(Signal::from_valid(out))
}

/// フレームの中で、次のマークに期待するもの
enum Expect {
    Leader,
    Bit,
}

/// タイミングのギャップの値は使わない。1 のスペースの許容幅を超えるスペースを、フレームの区切りとして読む
pub fn decode(signal: &Signal, timing: &Timing) -> Result<Message, DecodeError> {
    let fail = |index, kind| Err(DecodeError { index, kind });
    let mut frames = Vec::new();
    let mut bits = Vec::new();
    let mut expect = Expect::Leader;
    // マークと、それに続くスペースの組。最後の組だけスペースが無い（S1）
    for (k, pair) in signal.durations_us().chunks(2).enumerate() {
        let (mark, space) = (pair[0], pair.get(1).copied());
        expect = match (expect, space) {
            (Expect::Leader, _) if !within(mark, timing.leader_mark_us) => return fail(2 * k, DecodeErrorKind::LeaderMark),
            (Expect::Leader, None) => return fail(2 * k, DecodeErrorKind::EndsAfterLeaderMark),
            (Expect::Leader, Some(space)) if within(space, timing.leader_space_us) => Expect::Bit,
            (Expect::Leader, Some(_)) => return fail(2 * k + 1, DecodeErrorKind::LeaderSpace),
            (Expect::Bit, _) if !within(mark, timing.bit_mark_us) => return fail(2 * k, DecodeErrorKind::BitMark),
            (Expect::Bit, None) => Expect::Bit,
            (Expect::Bit, Some(space)) if within(space, timing.zero_space_us) => {
                bits.push(false);
                Expect::Bit
            }
            (Expect::Bit, Some(space)) if within(space, timing.one_space_us) => {
                bits.push(true);
                Expect::Bit
            }
            (Expect::Bit, Some(space)) if above(space, timing.one_space_us) => {
                frames.push(std::mem::take(&mut bits));
                Expect::Leader
            }
            (Expect::Bit, Some(_)) => return fail(2 * k + 1, DecodeErrorKind::Space),
        };
    }
    // 最後の組はスペースが無いので、ここへ来るのは終端のマークを読んだ後だけ
    frames.push(bits);
    Ok(Message(frames))
}

impl fmt::Display for GapUnknown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "フレームが 2 つ以上あるが、タイミングにギャップが無い")
    }
}

impl std::error::Error for GapUnknown {}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            DecodeErrorKind::LeaderMark => "リーダーのマークと合わない",
            DecodeErrorKind::LeaderSpace => "リーダーのスペースと合わない",
            DecodeErrorKind::BitMark => "ビットのマークと合わない",
            DecodeErrorKind::Space => "0、1、ギャップのどのスペースとも合わない",
            DecodeErrorKind::EndsAfterLeaderMark => "リーダーのマークで信号が終わっている",
        };
        write!(f, "{} 番目: {what}", self.index)
    }
}

impl std::error::Error for DecodeError {}
