use std::cmp::Ordering;
use std::fmt;

use crate::signal::Signal;
use crate::timing::{Timing, TimingError, TimingSpec};

/// 推定が成り立つ、記録のばらつきの上限（%）。I1 の定義域
pub const INFER_JITTER_PERCENT: u64 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InferError {
    /// 最初のマークがリーダーの長さでない
    NoLeader,
    /// リーダーのマークで信号が終わっている
    EndsAfterLeaderMark,
    /// ビットのスペースが 2 つ未満で、0 と 1 に分けられない
    TooFewBits,
    /// 推定した値が T1〜T3 を満たさない
    Inconsistent(TimingError),
}

pub fn infer_timing(signal: &Signal) -> Result<Timing, InferError> {
    // マークと、それに続くスペースの組。最後の組だけスペースが無い（S1）
    let pairs: Vec<(u32, Option<u32>)> = signal.durations_us().chunks(2).map(|pair| (pair[0], pair.get(1).copied())).collect();
    // I1 の定義域では、ビットのマークはリーダーのマークより 2 つ以上多いので、全マークの中央値はビットのマークになる
    let rough_bit_mark = lower_median(pairs.iter().map(|&(mark, _)| mark).collect()).ok_or(InferError::NoLeader)?;
    // I1 の定義域では、ビットのマークは rough_bit_mark の 1.1 / 0.9 ≈ 1.22 倍以下、リーダーのマークは 1.8 / 1.1 ≈ 1.64 倍以上。1.4 倍はその間
    let is_leader = |mark: u32| u64::from(mark) * 5 > u64::from(rough_bit_mark) * 7;

    let (mut leader_marks, mut leader_spaces, mut bit_marks, mut bit_spaces, mut gaps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (k, &(mark, space)) in pairs.iter().enumerate() {
        if is_leader(mark) {
            leader_marks.push(mark);
            leader_spaces.push(space.ok_or(InferError::EndsAfterLeaderMark)?);
            continue;
        }
        if k == 0 {
            return Err(InferError::NoLeader);
        }
        bit_marks.push(mark);
        let before_leader = pairs.get(k + 1).is_some_and(|&(next, _)| is_leader(next));
        match space {
            Some(space) if before_leader => gaps.push(space),
            Some(space) => bit_spaces.push(space),
            None => {}
        }
    }

    let (zero_space_us, one_space_us) = split_zero_one(bit_spaces).ok_or(InferError::TooFewBits)?;
    let spec = TimingSpec {
        leader_mark_us: lower_median(leader_marks).ok_or(InferError::NoLeader)?,
        leader_space_us: lower_median(leader_spaces).ok_or(InferError::EndsAfterLeaderMark)?,
        bit_mark_us: lower_median(bit_marks).ok_or(InferError::TooFewBits)?,
        zero_space_us,
        one_space_us,
        gap_us: lower_median(gaps),
    };
    Timing::new(spec).map_err(InferError::Inconsistent)
}

/// 中央値（偶数個なら小さいほう）。記録に現れた値のどれかを返すので、I1 の ± の幅を保つ。空なら None
fn lower_median(mut values: Vec<u32>) -> Option<u32> {
    values.sort_unstable();
    middle(&values)
}

fn middle(sorted: &[u32]) -> Option<u32> {
    sorted.get(sorted.len().checked_sub(1)? / 2).copied()
}

/// 昇順に並べ、隣り合う値の比が最大の所で 2 つに分け、それぞれの中央値を (0, 1) の順で返す。2 つ未満なら None。
/// I1 の定義域では、同じ種類のスペースの比は 1.22 以下、0 と 1 の比は 0.9 × 2.5 / 1.1 ≈ 2.05 以上
fn split_zero_one(mut spaces: Vec<u32>) -> Option<(u32, u32)> {
    spaces.sort_unstable();
    let cut = (1..spaces.len()).max_by_key(|&i| Ratio(spaces[i], spaces[i - 1]))?;
    let (zeros, ones) = spaces.split_at(cut);
    Some((middle(zeros)?, middle(ones)?))
}

/// 分子 / 分母。分母は 1 以上（S1）。大小は交差させた積で比べる（u32 どうしの積は u64 に収まる）
#[derive(PartialEq, Eq)]
struct Ratio(u32, u32);

impl Ord for Ratio {
    fn cmp(&self, other: &Ratio) -> Ordering {
        (u64::from(self.0) * u64::from(other.1)).cmp(&(u64::from(other.0) * u64::from(self.1)))
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Ratio) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for InferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InferError::NoLeader => write!(f, "最初のマークがリーダーの長さでない"),
            InferError::EndsAfterLeaderMark => write!(f, "リーダーのマークで信号が終わっている"),
            InferError::TooFewBits => write!(f, "ビットのスペースが 2 つ未満で、0 と 1 に分けられない"),
            InferError::Inconsistent(e) => write!(f, "推定した値が成り立たない: {e}"),
        }
    }
}

impl std::error::Error for InferError {}
