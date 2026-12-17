use std::fmt;
use std::ops::Deref;

/// デコードで一致とみなす幅（期待値に対する %）。
/// 受光器はマークを長く、スペースを短く出すが、その偏りは記録から推定したタイミングに含まれる。
/// 25 % は残りのばらつきを受ける幅で、IRremoteESP8266 の既定値と同じ
pub const TOLERANCE_PERCENT: u64 = 25;

/// タイミングの値（µs）。検査の前の形
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingSpec {
    pub leader_mark_us: u32,
    pub leader_space_us: u32,
    /// ビットのマークと、フレームの終端のマーク
    pub bit_mark_us: u32,
    pub zero_space_us: u32,
    pub one_space_us: u32,
    /// フレームの間のスペース。None は、フレームが 1 つの信号しか見ていないので分からないことを表す
    pub gap_us: Option<u32>,
}

/// T1〜T3 を満たすタイミング
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing(TimingSpec);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimingError {
    /// 値が 0 の項目の名前
    Zero(&'static str),
    /// 0 と 1 のスペースの許容幅が重なる（T2）
    ZeroOneOverlap,
    /// ギャップが 1 のスペースの許容幅を超えていない（T3）
    GapTooShort,
}

impl Timing {
    pub fn new(spec: TimingSpec) -> Result<Timing, TimingError> {
        let required = [
            ("leader_mark_us", spec.leader_mark_us),
            ("leader_space_us", spec.leader_space_us),
            ("bit_mark_us", spec.bit_mark_us),
            ("zero_space_us", spec.zero_space_us),
            ("one_space_us", spec.one_space_us),
        ];
        if let Some((name, _)) = required.into_iter().chain(spec.gap_us.map(|us| ("gap_us", us))).find(|&(_, us)| us == 0) {
            return Err(TimingError::Zero(name));
        }
        if u64::from(spec.zero_space_us) * (100 + TOLERANCE_PERCENT) >= u64::from(spec.one_space_us) * (100 - TOLERANCE_PERCENT) {
            return Err(TimingError::ZeroOneOverlap);
        }
        if spec.gap_us.is_some_and(|gap| !above(gap, spec.one_space_us)) {
            return Err(TimingError::GapTooShort);
        }
        Ok(Timing(spec))
    }
}

impl Deref for Timing {
    type Target = TimingSpec;

    fn deref(&self) -> &TimingSpec {
        &self.0
    }
}

/// |us − expected| ≤ τ × expected。u32 の値に 125 を掛けても u64 に収まる
pub(crate) fn within(us: u32, expected: u32) -> bool {
    u64::from(us.abs_diff(expected)) * 100 <= u64::from(expected) * TOLERANCE_PERCENT
}

/// us > (1 + τ) × expected
pub(crate) fn above(us: u32, expected: u32) -> bool {
    u64::from(us) * 100 > u64::from(expected) * (100 + TOLERANCE_PERCENT)
}

impl fmt::Display for TimingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimingError::Zero(name) => write!(f, "{name} が 0"),
            TimingError::ZeroOneOverlap => write!(f, "0 と 1 のスペースの許容幅（±{TOLERANCE_PERCENT} %）が重なる"),
            TimingError::GapTooShort => write!(f, "ギャップが 1 のスペースの許容幅（+{TOLERANCE_PERCENT} %）を超えていない"),
        }
    }
}

impl std::error::Error for TimingError {}
