//! ハブの接続を受け、信号を名前で登録し、送る
//!
//! 信号（SendableSignal）
//!   S1  長さは 1〜MAX_SEND_US µs、個数は MAX_DURATIONS 以下の奇数
//!   S2  send_line は、ハブの SendReader が読むと元の信号に戻る
//!   S3  is_same は反射的で対称。is_same(a, b) ⟺ 個数が同じで、どの位置も |aᵢ − bᵢ| ≤ max(200, max(aᵢ, bᵢ) / 10)
//!
//! ハブの行（Event::parse）
//!   E1  ハブが出すどの Line も、その文字列を読むと対応する Event になる。対応するものが無い行は None
//!   E2  どの文字列でも panic しない
//!
//! 受けた信号の記録（ReceivedLog）
//!   L1  番号は狭義単調増加で、受けた時刻（UNIX 時刻のミリ秒）以上
//!   L2  残るのは、MIN_DURATIONS 個以上の信号のうち、新しいほうから CAPACITY 件
//!   L3  after(x) は、番号が x より大きいものを、古い順に並べたもの
//!
//! 登録した信号（Remotes）
//!   R1  リモコンの名前は重ならず、1 つのリモコンの中でボタンの名前は重ならない。ボタンの無いリモコンは無い
//!   R2  put(r, b, s) の後、get(r, b) = s。ほかのボタンの信号と順番は変わらない。新しい名前は最後に加わる
//!   R3  remove(r, b) の後、get(r, b) = None。ほかのボタンの信号と順番は変わらない。(r, b) が無ければ None
//!   R4  from_json(to_json(x)) = x。R1 と S1 を満たさない JSON は誤り
//!
//! ハブとの接続（serve_hub）
//!   H1  最初の行が HELLO_TIMEOUT の間に hub でなければ切る
//!   H2  1 つのハブに同時に送る信号は 1 つ。待たせた信号は、頼まれた順に送る
//!   H3  送信の間と、終わってから ECHO_WINDOW の間に受けた信号は、自分の送信なので記録しない
//!   H4  send が Ok を返すのは、ハブが同じ個数の sent を返したときだけ
//!   H5  信号の長さ + REPLY_GRACE の間に返事が無ければ切る
//!   H6  同じハブが新しくつなぐと、古い接続を切る
//!   H7  SILENCE_TIMEOUT の間、何も届かなければ切る
//!   H8  切れたハブは statuses に出ない。送信の途中なら Disconnected
//!
//! HTTP（api）
//!   A1  /healthz のほかは、トークンが一致しなければ 401 で、何も変えず、何も送らない
//!   A2  ファイルに書けなければ 500 で、登録は変わらない
pub mod api;
mod event;
mod hubs;
mod received;
mod remotes;
mod signal;
mod store;

pub use event::{Event, HubId, InvalidHubId, Reply};
pub use hubs::{serve_hub, Disconnected, HubStatus, Hubs, Measured, SendFailure, ECHO_WINDOW, HELLO_TIMEOUT, REPLY_GRACE, SILENCE_TIMEOUT};
pub use received::{Received, ReceivedLog, CAPACITY, MIN_DURATIONS};
pub use remotes::{Button, InvalidName, Name, Remote, Remotes, MAX_NAME_CHARS};
pub use signal::{NotSendable, SendableSignal};
pub use store::Store;
