use core::fmt::{self, Write};

use embassy_sync::{blocking_mutex::raw::RawMutex, pipe::Pipe};

use crate::Line;

/// 行が空きに入りきらない
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

/// 出力の行を、読み手へ渡すまでためる。N はバイト数の上限
pub struct LineQueue<M: RawMutex, const N: usize>(Pipe<M, N>);

impl<M: RawMutex, const N: usize> LineQueue<M, N> {
    pub const fn new() -> Self {
        LineQueue(Pipe::new())
    }

    /// 行と LF を加える。入りきらなければ何も加えない
    pub fn push(&self, line: &Line<'_>) -> Result<(), Full> {
        if line.len() >= self.0.free_capacity() {
            return Err(Full);
        }
        writeln!(Writer(&self.0), "{line}").map_err(|_| Full)
    }

    /// 1 バイト以上がたまるまで待つ
    pub async fn read(&self, buf: &mut [u8]) -> usize {
        self.0.read(buf).await
    }

    /// 読めるものが無ければ 0
    pub fn try_read(&self, buf: &mut [u8]) -> usize {
        self.0.try_read(buf).unwrap_or(0)
    }

    pub fn clear(&self) {
        self.0.clear();
    }
}

impl<M: RawMutex, const N: usize> Default for LineQueue<M, N> {
    fn default() -> Self {
        LineQueue::new()
    }
}

struct Writer<'a, M: RawMutex, const N: usize>(&'a Pipe<M, N>);

impl<M: RawMutex, const N: usize> Write for Writer<'_, M, N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.try_write_all(s.as_bytes()).map_err(|_| fmt::Error)
    }
}
