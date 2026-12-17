use crate::Level;

/// RMT の 1 つの区間の長さの上限（15 ビット）
pub const MAX_SEGMENT_US: u16 = 0x7FFF;

/// 送れるマークとスペースの長さの上限（µs）。記録した信号のスペース（SIGNAL_END_US 未満）が収まる
pub const MAX_SEND_US: u16 = 2 * MAX_SEGMENT_US;

/// 記録と送信の、マークとスペースの数の上限。
/// 知られている最長のエアコンの信号は約 850（日立の 424 ビット）。2 回続けて送られても収まる大きさにする
pub const MAX_DURATIONS: usize = 2047;

const PREFIX: &[u8] = b"send ";

/// `send` の行として読めない
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidSend;

/// 行の中の位置
#[derive(Clone, Copy)]
enum State {
    /// PREFIX の先頭から matched バイトまで読んだ
    Prefix { matched: usize },
    /// 空白の後。整数の 1 文字目を待っている
    Separator,
    /// 整数の途中。value は 1〜MAX_SEND_US
    Integer { value: u16 },
    /// 最後の整数と CR の後
    CarriageReturn,
    /// 行の終わりまで読み捨てる
    Invalid,
}

/// `send 3285 1597 437` の行を 1 バイトずつ読む。N は 1 つの信号のマークとスペースの数の上限
pub struct SendReader<const N: usize> {
    state: State,
    durations_us: [u16; N],
    /// 読み終えた整数の数。N 以下
    len: usize,
}

impl<const N: usize> SendReader<N> {
    pub const fn new() -> Self {
        SendReader { state: State::Prefix { matched: 0 }, durations_us: [0; N], len: 0 }
    }

    /// 行が終わったら、その信号を返す
    pub fn push(&mut self, byte: u8) -> Option<Result<&[u16], InvalidSend>> {
        if byte == b'\n' {
            return Some(self.end_line());
        }
        self.state = match (self.state, byte) {
            (State::Prefix { matched }, _) if PREFIX[matched] == byte => {
                if matched + 1 == PREFIX.len() {
                    State::Separator
                } else {
                    State::Prefix { matched: matched + 1 }
                }
            }
            (State::Separator, b'1'..=b'9') => State::Integer { value: u16::from(byte - b'0') },
            (State::Integer { value }, b'0'..=b'9') => {
                let value = u32::from(value) * 10 + u32::from(byte - b'0');
                u16::try_from(value).ok().filter(|&us| us <= MAX_SEND_US).map_or(State::Invalid, |value| State::Integer { value })
            }
            (State::Integer { value }, b' ') => self.store(value, State::Separator),
            (State::Integer { value }, b'\r') => self.store(value, State::CarriageReturn),
            (State::Prefix { .. } | State::Separator | State::Integer { .. } | State::CarriageReturn | State::Invalid, _) => State::Invalid,
        };
        None
    }

    /// 入りきらなければ Invalid
    fn store(&mut self, value: u16, next: State) -> State {
        let Some(slot) = self.durations_us.get_mut(self.len) else {
            return State::Invalid;
        };
        *slot = value;
        self.len += 1;
        next
    }

    fn end_line(&mut self) -> Result<&[u16], InvalidSend> {
        let end = match self.state {
            State::Integer { value } => self.store(value, State::CarriageReturn),
            state => state,
        };
        let len = core::mem::take(&mut self.len);
        self.state = State::Prefix { matched: 0 };
        match end {
            State::CarriageReturn if len % 2 == 1 => Ok(&self.durations_us[..len]),
            _ => Err(InvalidSend),
        }
    }
}

impl<const N: usize> Default for SendReader<N> {
    fn default() -> Self {
        SendReader::new()
    }
}

/// マークかスペースの区間。us は 1〜MAX_SEGMENT_US
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub level: Level,
    pub us: u16,
}

/// マーク、スペース、…、マークの長さ（1〜MAX_SEND_US）を、RMT の区間に分ける
pub fn segments(durations_us: &[u16]) -> impl Iterator<Item = Segment> + '_ {
    durations_us.iter().enumerate().flat_map(|(i, &us)| {
        let level = if i % 2 == 0 { Level::Mark } else { Level::Space };
        let first = us.min(MAX_SEGMENT_US);
        [first, us - first].into_iter().filter(|&us| us > 0).map(move |us| Segment { level, us })
    })
}

#[cfg(kani)]
mod proofs;
