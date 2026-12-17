//! 性質 H1〜H8。時刻は tokio の止めた時計で進める
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use ir_hub_core::Climate;
use ir_hub_server::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout, Instant};

/// ハブの側
struct Hub(BufReader<DuplexStream>);

impl Hub {
    async fn say(&mut self, line: &str) {
        self.0.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        settle().await;
    }

    async fn hear(&mut self) -> String {
        let mut line = String::new();
        self.0.read_line(&mut line).await.unwrap();
        line
    }
}

/// サーバーの側のタスクが、届いたものを処理し終えるまで待つ。止めた時計は、動けるタスクが無くなってから進む
async fn settle() {
    sleep(Duration::from_millis(1)).await;
}

fn open(hubs: &Arc<Hubs>) -> (Hub, JoinHandle<Disconnected>) {
    let (hub, server) = tokio::io::duplex(64 * 1024);
    let hubs = Arc::clone(hubs);
    (Hub(BufReader::new(hub)), tokio::spawn(async move { serve_hub(server, &hubs).await }))
}

async fn connect(hubs: &Arc<Hubs>) -> (Hub, JoinHandle<Disconnected>) {
    let (mut hub, session) = open(hubs);
    hub.say(&format!("hub {ID}")).await;
    (hub, session)
}

async fn send(hubs: &Arc<Hubs>, signal: SendableSignal) -> JoinHandle<Result<(), SendFailure>> {
    let hubs = Arc::clone(hubs);
    let sending = tokio::spawn(async move { hubs.send(ID, signal).await });
    settle().await;
    sending
}

fn received(hubs: &Hubs) -> Vec<SendableSignal> {
    hubs.received_after(0).into_iter().map(|(received, _)| received.signal).collect()
}

#[tokio::test(start_paused = true)]
async fn status_follows_the_lines() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, _session) = connect(&hubs).await;
    let status = hubs.statuses()[0];
    assert_eq!((status.id, status.climate, status.rssi), (ID, None, None));

    hub.say("link server").await;
    hub.say("env 24.31 48.07").await;
    hub.say("rssi -52").await;
    let status = hubs.statuses()[0];
    assert_eq!(status.climate.unwrap().climate, Climate { centi_celsius: 2431, centi_percent: 4807 });
    assert_eq!(status.rssi, Some(-52));

    hub.say("env-error bus").await;
    assert_eq!(hubs.statuses()[0].climate, None);
}

#[tokio::test(start_paused = true)]
async fn h1_first_line_must_be_hub() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, session) = open(&hubs);
    hub.say("env 24.31 48.07").await;
    assert_eq!(session.await.unwrap(), Disconnected::NoHello);

    let start = Instant::now();
    let (_hub, session) = open(&hubs);
    assert_eq!(session.await.unwrap(), Disconnected::NoHello);
    assert_eq!(start.elapsed(), HELLO_TIMEOUT);
    assert!(hubs.statuses().is_empty());
}

#[tokio::test(start_paused = true)]
async fn h2_h4_sends_one_at_a_time_in_order() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, _session) = connect(&hubs).await;
    let first = send(&hubs, signal(&[400])).await;
    let second = send(&hubs, signal(&[500, 500, 500])).await;

    assert_eq!(hub.hear().await, "send 400\n");
    assert!(timeout(Duration::from_millis(500), hub.hear()).await.is_err());
    assert!(!first.is_finished());
    hub.say("sent 1").await;
    assert_eq!(first.await.unwrap(), Ok(()));

    assert_eq!(hub.hear().await, "send 500 500 500\n");
    hub.say("send-error").await;
    assert_eq!(second.await.unwrap(), Err(SendFailure::Interrupted));

    let third = send(&hubs, signal(&[400])).await;
    hub.say("invalid-send").await;
    assert_eq!(third.await.unwrap(), Err(SendFailure::Rejected));
}

#[tokio::test(start_paused = true)]
async fn h3_own_signal_is_not_recorded() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, _session) = connect(&hubs).await;
    let (own, other) = (long_signal(3000), long_signal(9000));
    let sending = send(&hubs, own.clone()).await;
    hub.say(&ir_line(&own)).await;
    hub.say(&format!("sent {}", own.durations_us().len())).await;
    assert_eq!(sending.await.unwrap(), Ok(()));
    hub.say(&ir_line(&own)).await;
    assert_eq!(received(&hubs), []);

    sleep(ECHO_WINDOW).await;
    hub.say(&ir_line(&other)).await;
    assert_eq!(received(&hubs), [other]);
}

#[tokio::test(start_paused = true)]
async fn h4_wrong_count_is_not_a_success() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, session) = connect(&hubs).await;
    let sending = send(&hubs, signal(&[400])).await;
    hub.say("sent 3").await;
    assert_eq!(sending.await.unwrap(), Err(SendFailure::Disconnected));
    assert_eq!(session.await.unwrap(), Disconnected::UnexpectedReply);
}

#[tokio::test(start_paused = true)]
async fn h5_no_reply() {
    let hubs = Arc::new(Hubs::default());
    let (_hub, session) = connect(&hubs).await;
    let start = Instant::now();
    let sending = send(&hubs, signal(&[40_000, 30_000, 30_000])).await;
    assert_eq!(sending.await.unwrap(), Err(SendFailure::NoReply));
    assert_eq!(start.elapsed(), Duration::from_millis(100) + REPLY_GRACE);
    assert_eq!(session.await.unwrap(), Disconnected::NoReply);
    assert!(hubs.statuses().is_empty());
}

#[tokio::test(start_paused = true)]
async fn h6_new_connection_replaces_the_old_one() {
    let hubs = Arc::new(Hubs::default());
    let (_old, old_session) = connect(&hubs).await;
    let (mut new, _new_session) = connect(&hubs).await;
    assert_eq!(old_session.await.unwrap(), Disconnected::Replaced);
    assert_eq!(hubs.statuses().len(), 1);
    let sending = send(&hubs, signal(&[400])).await;
    assert_eq!(new.hear().await, "send 400\n");
    new.say("sent 1").await;
    assert_eq!(sending.await.unwrap(), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn h7_silence() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, session) = connect(&hubs).await;
    sleep(SILENCE_TIMEOUT / 2).await;
    let start = Instant::now();
    hub.say("env 24.31 48.07").await;
    assert_eq!(session.await.unwrap(), Disconnected::Silent);
    assert_eq!(start.elapsed(), SILENCE_TIMEOUT);
    assert!(hubs.statuses().is_empty());
}

#[tokio::test(start_paused = true)]
async fn h8_disconnected_while_sending() {
    let hubs = Arc::new(Hubs::default());
    let (hub, session) = connect(&hubs).await;
    let sending = send(&hubs, signal(&[400])).await;
    drop(hub);
    assert_eq!(sending.await.unwrap(), Err(SendFailure::Disconnected));
    assert_eq!(session.await.unwrap(), Disconnected::Closed);
    assert!(hubs.statuses().is_empty());
    assert_eq!(hubs.send(ID, signal(&[400])).await, Err(SendFailure::NotConnected));
}

#[tokio::test(start_paused = true)]
async fn too_long_line() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, session) = connect(&hubs).await;
    hub.say(&"1".repeat(20_000)).await;
    assert_eq!(session.await.unwrap(), Disconnected::TooLongLine);
}

#[tokio::test(start_paused = true)]
async fn received_signals_tell_which_are_the_same() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, _session) = connect(&hubs).await;
    for first in [3000, 9000, 3100] {
        hub.say(&ir_line(&long_signal(first))).await;
    }
    // 短い信号はノイズとして除く
    hub.say("ir 98").await;
    let (ids, same): (Vec<u64>, Vec<Vec<u64>>) = hubs.received_after(0).into_iter().map(|(received, same)| (received.id, same)).unzip();
    assert_eq!(same, [vec![ids[2]], vec![], vec![ids[0]]]);
}

#[tokio::test(start_paused = true)]
async fn waits_for_the_next_signal() {
    let hubs = Arc::new(Hubs::default());
    let (mut hub, _session) = connect(&hubs).await;
    hub.say(&ir_line(&long_signal(3000))).await;
    let last = hubs.received_after(0)[0].0.id;

    let start = Instant::now();
    hubs.wait_received(0, Duration::from_secs(5)).await;
    assert_eq!(start.elapsed(), Duration::ZERO);
    hubs.wait_received(last, Duration::from_secs(5)).await;
    assert_eq!(start.elapsed(), Duration::from_secs(5));

    let waiting = tokio::spawn({
        let hubs = Arc::clone(&hubs);
        async move { hubs.wait_received(last, Duration::from_secs(30)).await }
    });
    settle().await;
    let start = Instant::now();
    hub.say(&ir_line(&long_signal(9000))).await;
    waiting.await.unwrap();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(hubs.received_after(last).len(), 1);
}
