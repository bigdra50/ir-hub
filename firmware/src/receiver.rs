//! 赤外線の受信モジュール

use core::cell::RefCell;

use critical_section::Mutex;
use embassy_time::{Duration, Timer};
use esp_hal::{
    gpio::{Event, Input, Io},
    handler,
    interrupt::Priority,
    ram,
    rtc_cntl::Rwdt,
    time::Instant,
};
use heapless::Deque;
use ir_hub_core::{Edge, Level, Line, Recorder};

use crate::{output::broadcast, MAX_DURATIONS};

/// 割り込みから record へ渡す変化の数の上限。
/// 変化は 1 ms に 2 回ほどなので、ほかのタスクが record を数百 ms 待たせても収まる
const MAX_PENDING_EDGES: usize = 1024;

/// 信号の終わりの判定（SIGNAL_END_US）より十分に短くする
const POLL_INTERVAL: Duration = Duration::from_millis(5);

struct Receiver {
    pin: Input<'static>,
    edges: Deque<Edge, MAX_PENDING_EDGES>,
    lost: u32,
}

static RECEIVER: Mutex<RefCell<Option<Receiver>>> = Mutex::new(RefCell::new(None));

pub fn listen(mut io: Io<'_>, pin: Input<'static>) {
    io.set_interrupt_handler(on_edge);
    critical_section::with(|cs| {
        let mut receiver = RECEIVER.borrow_ref_mut(cs);
        receiver.insert(Receiver { pin, edges: Deque::new(), lost: 0 }).pin.listen(Event::AnyEdge);
    });
}

/// ウォッチドッグもここで戻す。どのタスクが executor を止めても、record が動かなくなるので再起動する
#[embassy_executor::task]
pub async fn record(mut watchdog: Rwdt) {
    let mut recorder = Recorder::<MAX_DURATIONS>::new();
    loop {
        watchdog.feed();
        // 変化を取り出す前に時刻を読む。逆にすると、その間の変化を渡さずに idle を呼ぶことになる（Recorder の前提）
        let now_us = now_us();
        while let Some(edge) = pop_edge() {
            if let Some(recording) = recorder.edge(edge) {
                broadcast(&recording.into());
            }
        }
        if let Some(recording) = recorder.idle(now_us) {
            broadcast(&recording.into());
        }
        let lost = take_lost();
        if lost > 0 {
            broadcast(&Line::IrLost(lost));
        }
        Timer::after(POLL_INTERVAL).await;
    }
}

/// 時刻は変化の長さになるので、Wi-Fi の割り込みやフラッシュの読み込みに待たされないようにする
#[handler(priority = Priority::max())]
#[ram]
fn on_edge() {
    let at_us = now_us();
    critical_section::with(|cs| {
        let mut receiver = RECEIVER.borrow_ref_mut(cs);
        let Some(Receiver { pin, edges, lost }) = receiver.as_mut() else { return };
        // レベルを読む前に消す。読んだ後の変化は、次の割り込みになる
        pin.clear_interrupt();
        let level = if pin.is_low() { Level::Mark } else { Level::Space };
        if edges.push_back(Edge { at_us, level }).is_err() {
            *lost = lost.saturating_add(1);
        }
    });
}

fn pop_edge() -> Option<Edge> {
    critical_section::with(|cs| RECEIVER.borrow_ref_mut(cs).as_mut()?.edges.pop_front())
}

fn take_lost() -> u32 {
    critical_section::with(|cs| RECEIVER.borrow_ref_mut(cs).as_mut().map_or(0, |receiver| core::mem::take(&mut receiver.lost)))
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}
