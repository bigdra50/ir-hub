use std::fmt;

/// 受光器が見たパルス列。µs の長さが、マーク、スペース、マーク…の順に並ぶ（S1）
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal(Vec<u32>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalError {
    Empty,
    /// 長さが偶数。最後がスペースになっている
    EndsWithSpace { len: usize },
    ZeroDuration { index: usize },
}

impl Signal {
    pub fn new(durations_us: Vec<u32>) -> Result<Signal, SignalError> {
        if durations_us.is_empty() {
            return Err(SignalError::Empty);
        }
        if durations_us.len() % 2 == 0 {
            return Err(SignalError::EndsWithSpace { len: durations_us.len() });
        }
        match durations_us.iter().position(|&us| us == 0) {
            Some(index) => Err(SignalError::ZeroDuration { index }),
            None => Ok(Signal(durations_us)),
        }
    }

    /// 呼ぶ側が S1 を保証する
    pub(crate) fn from_valid(durations_us: Vec<u32>) -> Signal {
        debug_assert!(durations_us.len() % 2 == 1 && durations_us.iter().all(|&us| us > 0));
        Signal(durations_us)
    }

    pub fn durations_us(&self) -> &[u32] {
        &self.0
    }
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignalError::Empty => write!(f, "パルス列が空"),
            SignalError::EndsWithSpace { len } => write!(f, "パルス列の長さ {len} が偶数（スペースで終わっている）"),
            SignalError::ZeroDuration { index } => write!(f, "{index} 番目の長さが 0"),
        }
    }
}

impl std::error::Error for SignalError {}
