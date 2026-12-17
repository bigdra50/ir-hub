//! 出力の行を、USB とサーバーのそれぞれの列にためる。
//! 読み手がいない間は列がいっぱいになり、入りきらない行を捨てる

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use ir_hub_core::{Line, LineQueue};

/// 最長の信号（MAX_DURATIONS）の行は、長さが 4 桁ずつなら約 10 KB
pub type Queue = LineQueue<CriticalSectionRawMutex, { 16 * 1024 }>;

pub static USB: Queue = Queue::new();
pub static SERVER: Queue = Queue::new();

pub fn broadcast(line: &Line<'_>) {
    for queue in [&USB, &SERVER] {
        let _ = queue.push(line);
    }
}
