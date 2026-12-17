use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ir_hub_core::Climate;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{sleep_until, timeout, timeout_at, Instant};

use crate::{Event, HubId, Received, ReceivedLog, Reply, SendableSignal};

pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// ハブは 10 秒ごとに env か env-error を送るので、3 回続けて届かなければ切れている
pub const SILENCE_TIMEOUT: Duration = Duration::from_secs(35);

/// 信号を送り終えてから返事が届くまでの時間の上限
pub const REPLY_GRACE: Duration = Duration::from_secs(3);

/// ハブは自分が送った信号も受ける。その ir の行は、sent の行の前にも後にも届く
pub const ECHO_WINDOW: Duration = Duration::from_millis(500);

/// 1 つのハブで待たせる送信の数
const MAX_WAITING: usize = 8;

/// ハブの最長の行（5 桁の長さが MAX_DURATIONS 個）は約 12 KB
const MAX_LINE: usize = 16 * 1024;

/// つながっているハブと、受けた信号
#[derive(Default)]
pub struct Hubs {
    state: Mutex<State>,
    last_received: watch::Sender<u64>,
}

#[derive(Default)]
struct State {
    connected: BTreeMap<HubId, Connected>,
    received: ReceivedLog,
    last_session: u64,
}

struct Connected {
    session: u64,
    requests: mpsc::Sender<Request>,
    climate: Option<Measured>,
    rssi: Option<i8>,
}

struct Request {
    signal: SendableSignal,
    done: oneshot::Sender<Result<(), SendFailure>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubStatus {
    pub id: HubId,
    /// 最後の測定。測れなかった後は None
    pub climate: Option<Measured>,
    pub rssi: Option<i8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub climate: Climate,
    /// UNIX 時刻のミリ秒
    pub at_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendFailure {
    NotConnected,
    /// 待っている送信が多すぎる
    Busy,
    /// 赤外線の送信が途中で切れた
    Interrupted,
    /// ハブが行を信号として読めなかった
    Rejected,
    NoReply,
    Disconnected,
}

/// 接続が終わった理由
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disconnected {
    Closed,
    NoHello,
    TooLongLine,
    /// 頼んでいない返事か、個数の違う sent
    UnexpectedReply,
    NoReply,
    /// 同じハブが新しくつないだ
    Replaced,
    Silent,
}

impl Hubs {
    /// 番号の順
    pub fn statuses(&self) -> Vec<HubStatus> {
        self.state().connected.iter().map(|(&id, hub)| HubStatus { id, climate: hub.climate, rssi: hub.rssi }).collect()
    }

    /// ハブが送り終えるまで待つ
    pub async fn send(&self, id: HubId, signal: SendableSignal) -> Result<(), SendFailure> {
        let (done, result) = oneshot::channel();
        {
            let state = self.state();
            let hub = state.connected.get(&id).ok_or(SendFailure::NotConnected)?;
            hub.requests.try_send(Request { signal, done }).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => SendFailure::Busy,
                mpsc::error::TrySendError::Closed(_) => SendFailure::Disconnected,
            })?;
        }
        result.await.unwrap_or(Err(SendFailure::Disconnected))
    }

    /// 番号が after より大きい信号と、それと同じ信号の番号
    pub fn received_after(&self, after: u64) -> Vec<(Received, Vec<u64>)> {
        let log = &self.state().received;
        log.after(after).map(|received| (received.clone(), log.same_as(received))).collect()
    }

    pub fn received(&self, id: u64) -> Option<SendableSignal> {
        self.state().received.get(id).map(|received| received.signal.clone())
    }

    /// 番号が after より大きい信号を受けるか、limit が過ぎるまで待つ
    pub async fn wait_received(&self, after: u64, limit: Duration) {
        let mut last_received = self.last_received.subscribe();
        let _ = timeout(limit, last_received.wait_for(|&last| last > after)).await;
    }

    fn record(&self, hub: HubId, signal: SendableSignal) {
        let id = self.state().received.push(unix_ms(), hub, signal);
        if let Some(id) = id {
            self.last_received.send_replace(id);
        }
    }

    /// 同じハブの古い接続は、requests が閉じるので終わる
    fn join(&self, id: HubId) -> Session<'_> {
        let (tx, requests) = mpsc::channel(MAX_WAITING);
        let mut state = self.state();
        state.last_session += 1;
        let session = state.last_session;
        state.connected.insert(id, Connected { session, requests: tx, climate: None, rssi: None });
        Session { hubs: self, id, session, requests }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("ロックしたまま panic する処理は無い")
    }
}

/// hubs に載っている接続。捨てると hubs から消える
struct Session<'a> {
    hubs: &'a Hubs,
    id: HubId,
    session: u64,
    requests: mpsc::Receiver<Request>,
}

impl Session<'_> {
    /// 新しい接続に置き換わっていれば、何もしない
    fn update(&self, change: impl FnOnce(&mut Connected)) {
        if let Some(hub) = self.hubs.state().connected.get_mut(&self.id).filter(|hub| hub.session == self.session) {
            change(hub);
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let mut state = self.hubs.state();
        if state.connected.get(&self.id).is_some_and(|hub| hub.session == self.session) {
            state.connected.remove(&self.id);
        }
    }
}

/// 返事を待っている送信
struct Sending {
    count: usize,
    done: oneshot::Sender<Result<(), SendFailure>>,
    deadline: Instant,
}

/// 接続が終わるまで続ける。
/// 送信の途中で同じハブが新しくつないだときは、返事が届くか H5 の時間が過ぎてから終わる
pub async fn serve_hub<S: AsyncRead + AsyncWrite>(stream: S, hubs: &Hubs) -> Disconnected {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = Lines { reader, buf: Vec::new() };
    let id = match timeout(HELLO_TIMEOUT, lines.next()).await {
        Ok(Ok(line)) => match Event::parse(&line) {
            Some(Event::Hub(id)) => id,
            _ => return Disconnected::NoHello,
        },
        Ok(Err(reason)) => return reason,
        Err(_) => return Disconnected::NoHello,
    };
    let mut session = hubs.join(id);
    let mut sending: Option<Sending> = None;
    let mut heard_at = Instant::now();
    let mut echo_until = heard_at;
    loop {
        let silent_at = heard_at + SILENCE_TIMEOUT;
        let deadline = sending.as_ref().map_or(silent_at, |sending| sending.deadline.min(silent_at));
        tokio::select! {
            line = lines.next() => {
                let line = match line {
                    Ok(line) => line,
                    Err(reason) => return reason,
                };
                heard_at = Instant::now();
                match Event::parse(&line) {
                    Some(Event::Reply(reply)) => {
                        let Some(Sending { count, done, .. }) = sending.take() else { return Disconnected::UnexpectedReply };
                        let result = match reply {
                            Reply::Sent(sent) if sent == count => Ok(()),
                            Reply::Sent(_) => return Disconnected::UnexpectedReply,
                            Reply::Interrupted => Err(SendFailure::Interrupted),
                            Reply::Rejected => Err(SendFailure::Rejected),
                        };
                        let _ = done.send(result);
                        echo_until = heard_at + ECHO_WINDOW;
                    }
                    Some(Event::Received(signal)) => {
                        if sending.is_none() && heard_at >= echo_until {
                            hubs.record(id, signal);
                        }
                    }
                    Some(Event::Climate(climate)) => session.update(|hub| hub.climate = Some(Measured { climate, at_ms: unix_ms() })),
                    Some(Event::ClimateError) => session.update(|hub| hub.climate = None),
                    Some(Event::Rssi(dbm)) => session.update(|hub| hub.rssi = Some(dbm)),
                    Some(Event::Hub(_)) | None => {}
                }
            }
            request = session.requests.recv(), if sending.is_none() => {
                let Some(Request { signal, done }) = request else { return Disconnected::Replaced };
                let deadline = Instant::now() + signal.length() + REPLY_GRACE;
                match timeout_at(deadline, writer.write_all(signal.send_line().as_bytes())).await {
                    Ok(Ok(())) => sending = Some(Sending { count: signal.durations_us().len(), done, deadline }),
                    Ok(Err(_)) => return Disconnected::Closed,
                    Err(_) => {
                        let _ = done.send(Err(SendFailure::NoReply));
                        return Disconnected::NoReply;
                    }
                }
            }
            () = sleep_until(deadline) => {
                if Instant::now() >= silent_at {
                    return Disconnected::Silent;
                }
                // 続けて使うと、遅れて届いた返事を、次の送信の返事と取り違える
                if let Some(Sending { done, .. }) = sending.take() {
                    let _ = done.send(Err(SendFailure::NoReply));
                }
                return Disconnected::NoReply;
            }
        }
    }
}

/// next を途中でやめても、読んだ分は buf に残る
struct Lines<R> {
    reader: R,
    buf: Vec<u8>,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    /// 改行を含まない 1 行
    async fn next(&mut self) -> Result<String, Disconnected> {
        loop {
            let end = self.buf.iter().position(|&byte| byte == b'\n');
            if end.unwrap_or(self.buf.len()) > MAX_LINE {
                return Err(Disconnected::TooLongLine);
            }
            if let Some(end) = end {
                let line: Vec<u8> = self.buf.drain(..=end).collect();
                return Ok(String::from_utf8_lossy(&line[..end]).into_owned());
            }
            self.buf.reserve(4096);
            match self.reader.read_buf(&mut self.buf).await {
                Ok(1..) => {}
                Ok(0) | Err(_) => return Err(Disconnected::Closed),
            }
        }
    }
}

pub(crate) fn unix_ms() -> u64 {
    // 1970 年より前の時計は 0 として扱う
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

impl fmt::Display for SendFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SendFailure::NotConnected => "ハブがつながっていない",
            SendFailure::Busy => "待っている送信が多すぎる",
            SendFailure::Interrupted => "赤外線の送信が途中で切れた",
            SendFailure::Rejected => "ハブが信号を読めなかった",
            SendFailure::NoReply => "ハブから返事が無い",
            SendFailure::Disconnected => "送信の途中でハブが切れた",
        })
    }
}

impl fmt::Display for Disconnected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Disconnected::Closed => "ハブが切った",
            Disconnected::NoHello => "最初の行が hub でない",
            Disconnected::TooLongLine => "行が長すぎる",
            Disconnected::UnexpectedReply => "送信と合わない返事が届いた",
            Disconnected::NoReply => "送信の返事が無い",
            Disconnected::Replaced => "同じハブが新しくつないだ",
            Disconnected::Silent => "何も届かない",
        })
    }
}
