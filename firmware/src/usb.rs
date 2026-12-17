//! USB のシリアル

use embassy_time::{with_timeout, Duration};
use esp_hal::{
    usb::usb_serial_jtag::{TxError, UsbSerialJtagRx, UsbSerialJtagTx},
    Async,
};
use ir_hub_core::SendReader;

use crate::{
    output,
    transmitter::{serve, SharedTransmitter},
    MAX_DURATIONS,
};

/// PC が読んでいれば 64 バイトは 1 ms ほどで届く。これを超えたら、読んでいないとみなす
const WRITE_TIMEOUT: Duration = Duration::from_millis(100);

/// USB の 1 パケットの大きさ
const PACKET: usize = 64;

/// 途中で捨てた行の終わり。改行だけだと、切れた `ir` の行が短い信号に見える
const CUT: &[u8] = b"!\n";

#[embassy_executor::task]
pub async fn read(mut usb: UsbSerialJtagRx<'static, Async>, transmitter: &'static SharedTransmitter) {
    let mut reader = SendReader::<MAX_DURATIONS>::new();
    let mut buf = [0; PACKET];
    loop {
        // 読み取りは失敗しない（esp-hal の read_async の説明）
        let len = usb.read_async(&mut buf).await.unwrap_or(0);
        serve(&buf[..len], &mut reader, transmitter, &output::USB).await;
    }
}

/// PC が読んでいない間は、たまった行を捨てる。残すと、読み始めたときに古い行が並ぶ
#[embassy_executor::task]
pub async fn write(mut usb: UsbSerialJtagTx<'static, Async>) {
    let mut buf = [0; PACKET];
    // 前の行を途中で捨てたので、CUT がまだ出ていない
    let mut line_is_open = false;
    loop {
        let len = output::USB.read(&mut buf).await;
        let written = with_timeout(WRITE_TIMEOUT, async {
            if line_is_open {
                write_all(&mut usb, CUT).await?;
            }
            write_all(&mut usb, &buf[..len]).await?;
            usb.flush_async().await
        });
        line_is_open = !matches!(written.await, Ok(Ok(())));
        if line_is_open {
            output::USB.clear();
        }
    }
}

async fn write_all(usb: &mut UsbSerialJtagTx<'_, Async>, mut rest: &[u8]) -> Result<(), TxError> {
    while !rest.is_empty() {
        // write_async は 1 バイト以上を書く
        let written = usb.write_async(rest).await?;
        rest = &rest[written..];
    }
    Ok(())
}
