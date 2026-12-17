//! 赤外線ハブ（firmware/ir-hub）の、ハードウェアに触れない部分。
//!
//! 記録（Recorder）
//!   受信モジュールの出力の変化を、マークとスペースの長さ（µs）の列にする。
//!   END = SIGNAL_END_US、N = Recorder の容量
//!   前提  変化の時刻は減らない。idle(now) を呼ぶ前に、now までの変化をすべて渡してある
//!   R1  長さ d₁…dₖ（k は N 以下の奇数、各 dᵢ ≥ 1、スペースは END 未満）の信号を渡した後、最後の変化から END 以上たって
//!       idle を呼ぶと Complete(d₁…dₖ) になる。END 未満なら None で、記録は続く
//!   R2  最後の変化から END 以上たって次のマークが始まると、idle を挟まなくても、その変化で R1 と同じ値になる。
//!       次の信号の記録は、そのマークから始まる
//!   R3  いまと同じレベルへの変化は無視する（間の変化を取りこぼしたときの形）
//!   R4  k > N なら Complete の代わりに Overflow になる。続く信号の記録には影響しない
//!   R5  前提を満たすどの変化の列でも、Complete の列の長さは奇数で、各要素は 1 以上
//!   記録の間にマークが終わらないときは、終わるまで待つ。長さは u32::MAX で頭打ちにする
//!
//! 温湿度（parse_measurement）
//!   C1  CRC の合う 6 バイトなら Ok。温度は −45 + 175 × Sₜ / 65535 ℃、湿度は −6 + 125 × Sₕ / 65535 % を
//!       0〜100 % に収めた値で、どちらも 0.01 の単位に四捨五入する
//!   C2  CRC の合う 6 バイトのうち 1 ビットだけが変わると Err
//!
//! 送信（SendReader、segments）
//!   前提なし。SendReader はどのバイト列も受け取れる
//!   L1  `send` と、空白 1 つずつで区切った奇数個（N 以下）の 1〜MAX_SEND_US の整数の行を渡すと、行の終わりで Ok になる。
//!       行の終わりは LF か CRLF
//!   L2  それ以外の行は Err。整数の先頭の 0 と符号は受け付けない
//!   L3  Err の行は、次の行の結果に影響しない
//!   L4  数が N を超える行は Err
//!   G1  segments は長さの列を 1〜MAX_SEGMENT_US の区間に分ける。同じレベルの続く区間をつなぐと元の列に戻る
//!   G2  区間の数は、元の列の数の 2 倍以下
//!
//! 出力（Line）は 1 件が 1 行の ASCII。形は Line の各項目に書く
#![no_std]

mod climate;
mod line;
mod recorder;
mod sender;

pub use climate::{parse_measurement, Climate, CrcMismatch};
pub use line::{Line, SensorError};
pub use recorder::{Edge, Level, Recorder, Recording, SIGNAL_END_US};
pub use sender::{segments, InvalidSend, Segment, SendReader, MAX_SEGMENT_US, MAX_SEND_US};
