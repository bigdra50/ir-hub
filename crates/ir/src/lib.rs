//! 赤外線リモコンの信号（パルスの間隔で 0 と 1 を表す形式）のエンコードとデコード。
//! パルス列とビット列を相互に変換し、記録したパルス列からタイミングを推定する。
//!
//! 信号は 1 つ以上のフレームで、フレームの間にギャップ（長いスペース）が入る。フレームの形は
//!   リーダーのマーク、リーダーのスペース、（ビットのマーク、0 か 1 のスペース）× ビット数、終端のマーク
//! マークは搬送波が出ている区間、スペースは出ていない区間。長さの単位は µs。
//! 終端のマークの長さはビットのマークと同じ。
//!
//! 一致の判定（F はフレーム数、nᵢ はフレーム i のビット数、τ = TOLERANCE_PERCENT / 100）
//!   within(x, e) ⟺ |x − e| ≤ τ × e
//!   above(x, e)  ⟺ x > (1 + τ) × e
//!
//! 型の不変条件
//!   S1  Signal: 長さは奇数（マークで始まりマークで終わる）。各要素は 1 以上
//!   T1  Timing: 各値は 1 以上
//!   T2  Timing: (1 + τ) × zero_space < (1 − τ) × one_space（0 と 1 の許容幅が重ならない）
//!   T3  Timing: ギャップがあれば above(gap, one_space)
//!   M1  Message: フレームは 1 つ以上。フレームのビット数は 0 でもよい
//!
//! エンコードとデコード（encode、decode）
//!   E1  encode(m, p) = Ok(s) なら、s の長さは 4F − 1 + 2 × Σ nᵢ
//!   E2  encode(m, p) が誤りになるのは、F ≥ 2 かつ p にギャップが無いときだけ
//!   R1  encode(m, p) = Ok(s) なら decode(s, p) = Ok(m)
//!   R2  s = encode(m, p)、r と s の長さが同じで、ギャップの位置では above(rᵢ, one_space)、
//!       ほかの位置では within(rᵢ, sᵢ) なら、decode(r, p) = Ok(m)
//!   R3  decode(r, p) = Ok(m′) なら、r は m′ について R2 の前提を満たす（R2 の逆）
//!   D1  r が m について R2 の前提を満たし、r′ は r の位置 i の要素だけを、その位置で一致しない値に換えたものなら、
//!       decode(r′, p) = Err(e) で、e.index = i、e.kind は位置 i に期待したもの。
//!       マークとリーダーのスペースの位置で一致しない値は、within を満たさない値。
//!       ビットのスペースとギャップの位置では、0 のスペース、1 のスペース、ギャップのどれにもならない値で、e.kind は Space
//!   D2  decode(r, p) = Err(e) なら、e.index は r の添字。リーダーのマークで r が終わるときは、最後の添字と EndsAfterLeaderMark
//!
//! 推定（infer_timing）
//!   I1  次の定義域で、infer_timing(r) = Ok(p̂)。p̂ の各値は p の値の ±INFER_JITTER_PERCENT % にあり、
//!       p̂ にギャップがあるのは F ≥ 2 のときだけで、decode(r, p̂) = Ok(m)
//!         - r は encode(m, p) と長さが同じで、各要素は対応する要素の ±INFER_JITTER_PERCENT % にある
//!         - leader_mark ≥ 2 × bit_mark、one_space ≥ 2.5 × zero_space、gap ≥ 2.5 × one_space
//!         - m は 0 のビットと 1 のビットを、それぞれ 1 つ以上含む
//!       定義域の外の結果は未規定（誤りか、T1〜T3 を満たす何らかのタイミング）
//!
//! ビットとバイト
//!   B1  ビット数が 8 の倍数なら from_bytes(to_bytes(b, o), o) = b。8 の倍数でなければ to_bytes は None
//!   B2  to_bytes(from_bytes(x, o), o) = Some(x)
//!   B3  to_bytes(b, MsbFirst) の各バイトは、to_bytes(b, LsbFirst) の対応するバイトのビットを逆順にしたもの
//!   V1  行の長さがそろっていれば、i ∈ varying_positions(rows) ⟺ 位置 i の値が異なる 2 行がある。
//!       そろっていなければ None
//!
//! 機種ごとの信号の組み立ては nocria。性質はモジュールの先頭に書く
//!
//! ギャップの長さはタイミングごとに 1 つ。フレームの間ごとに違うギャップは表せない（デコードは受け付ける）。

mod bits;
mod codec;
mod infer;
pub mod nocria;
mod signal;
mod timing;

pub use bits::{from_bytes, to_bytes, varying_positions, BitOrder};
pub use codec::{decode, encode, DecodeError, DecodeErrorKind, GapUnknown, Message};
pub use infer::{infer_timing, InferError, INFER_JITTER_PERCENT};
pub use signal::{Signal, SignalError};
pub use timing::{Timing, TimingError, TimingSpec, TOLERANCE_PERCENT};
