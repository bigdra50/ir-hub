//! ハブの接続を受け、部屋と機器を登録し、信号を送る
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
//! エアコン（Model、Setting、Aircon）
//!   M1  accepts(run) ⟺ run は、modes のどれかの運転で、温度が min から step 刻みで max まで、風量が fans の中。
//!       選べない項目は None。signal(On(run)) が Some ⟺ accepts(run)。initial は accepts を満たす
//!   M2  違う設定の信号は違う（同じ時刻のとき）
//!   M3  Setting を JSON にして読むと元に戻る。知らない項目は誤り
//!   M4  runs は、運転ごとに最後に送った設定を、新しい順に並べたもの。last は、停止も含めて最後に送った設定。
//!       これを満たさない JSON は誤り
//!
//! 部屋、機器、ボタン（Home）
//!   D1  番号は重ならない。新しい番号は、それまでに付けたどの番号より大きい
//!   D2  名前は、部屋どうし、同じ部屋の機器どうしで重ならない。同じ機器のボタンどうしで、働きも名前も重ならない
//!   D3  1 つのハブは、多くても 1 つの部屋に割り当てる
//!   D4  操作は、指した番号のものと、その中にあるものだけを変える。ほかのものの内容と順番は変わらない
//!   D5  操作が誤りなら、何も変わらない
//!   D6  from_json(to_json(x)) = x。D1〜D3、D7、S1 を満たさない JSON は誤り
//!   D7  ボタンの働きは、機器の種類の functions の中にある。last が指すボタンは、その機器にある
//!
//! ハブとの接続（serve_hub）。H2〜H4、H6、H8 は、手順の全状態を specs/HubSession.tla で調べる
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
//!   A3  機器の信号は、機器のある部屋のハブだけに送る。ハブを割り当てていなければ 409 で、送らない
//!   A4  機器の last と runs は、送り終えた後にだけ変わる
mod aircon;
pub mod api;
mod appliance;
mod event;
mod home;
mod hubs;
mod name;
mod received;
mod signal;
mod store;

pub use aircon::{Aircon, Celsius, Fan, InvalidCelsius, InvalidFan, Mode, ModeSpec, Model, Run, Sent, Setting, TemperatureKind, TemperatureSpec};
pub use appliance::{Appliance, Function};
pub use event::{Event, HubId, InvalidHubId, Reply};
pub use home::{Button, ButtonId, Device, DeviceId, DeviceKind, Home, HomeError, Label, NewDevice, Pressed, Remote, Room, RoomId};
pub use hubs::{serve_hub, Disconnected, HubStatus, Hubs, Measured, SendFailure, ECHO_WINDOW, HELLO_TIMEOUT, REPLY_GRACE, SILENCE_TIMEOUT};
pub use name::{InvalidName, Name, MAX_NAME_CHARS};
pub use received::{Received, ReceivedLog, CAPACITY, MIN_DURATIONS};
pub use signal::{NotSendable, SendableSignal};
pub use store::{Store, UpdateError};
