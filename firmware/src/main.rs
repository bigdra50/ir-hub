//! 赤外線ハブ（XIAO ESP32C3）のファームウェア。信号は長さの列としてだけ扱い、機器の種類には関わらない。
//! 受信したリモコンの信号と、10 秒ごとの温湿度を、USB のシリアルへ 1 件 1 行で出す。行の形は ir_hub_core::Line。
//! USB のシリアルから `send 3285 1597 437` のような行を受け取ると、その長さの信号を赤外線で送る
#![no_std]
#![no_main]

use core::cell::RefCell;
use core::fmt::Write;

use critical_section::Mutex;
use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{self, Event, Input, InputConfig, Io, Pull},
    handler,
    i2c::master::{Config as I2cConfig, I2c},
    rmt::{CarrierConfig, PulseCode, Rmt, RmtConfig, TxChannel, TxConfig, TxError},
    time::{Instant, Rate},
    usb::usb_serial_jtag::UsbSerialJtag,
    Blocking,
};
use heapless::{Deque, Vec};
use ir_hub_core::{parse_measurement, segments, Climate, Edge, InvalidSend, Level, Line, Recorder, Segment, SendReader, SensorError};

esp_bootloader_esp_idf::esp_app_desc!();

/// 知られている最長のエアコンの信号は約 850（日立の 424 ビット）。2 回続けて送られても収まる大きさにする
const MAX_DURATIONS: usize = 2047;

/// 割り込みから主ループへ渡す変化の数の上限。
/// 赤外線を送る間は主ループが止まり、自分の信号を受けた変化がたまる。エアコンの信号（約 530）が入る大きさにする
const MAX_PENDING_EDGES: usize = 1024;

/// 1 つの信号の RMT の符号の数の上限。segments は長さの数の 2 倍以下の区間を返し、符号は 2 区間ずつを持つ
const MAX_CODES: usize = MAX_DURATIONS;

/// 点灯の割合。LED に流れる電流の平均を抑える。リモコンで広く使われる 1/3 に近い値
const CARRIER_DUTY_PERCENT: u8 = 33;

const CLIMATE_INTERVAL_US: u64 = 10_000_000;

const SHT41_ADDRESS: u8 = 0x44;
const SHT41_MEASURE_HIGH_PRECISION: u8 = 0xFD;
/// データシートの最長は 8.3 ms
const SHT41_MEASURE_MS: u32 = 10;

struct Receiver {
    pin: Input<'static>,
    edges: Deque<Edge, MAX_PENDING_EDGES>,
    lost: u32,
}

static RECEIVER: Mutex<RefCell<Option<Receiver>>> = Mutex::new(RefCell::new(None));

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    // 赤外線 LED の電流は、短い点滅を前提に決めてある。送信していない間は消灯にする（idle_level）
    let carrier = CarrierConfig::default().with_frequency(Rate::from_khz(38)).with_duty_percent(CARRIER_DUTY_PERCENT);
    let tx_config = TxConfig::default().with_tick_rate(Rate::from_mhz(1)).with_idle_level(gpio::Level::Low).with_carrier(carrier);
    let rmt = Rmt::new(peripherals.RMT, RmtConfig::default()).unwrap();
    let mut transmitter = rmt.tx_channel(peripherals.RMT_CH0, tx_config).unwrap().with_pin(peripherals.GPIO4);

    let usb = UsbSerialJtag::new(peripherals.USB_DEVICE, peripherals.GPIO19, peripherals.GPIO18, Default::default()).unwrap();
    let mut console = Console { usb, line_is_open: false };

    let mut i2c = I2c::new(peripherals.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(100)))
        .unwrap()
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7);

    let mut io = Io::new(peripherals.IO_MUX);
    io.set_interrupt_handler(on_receiver_edge);
    let pin = Input::new(peripherals.GPIO5, InputConfig::default().with_pull(Pull::Up));
    critical_section::with(|cs| {
        let mut receiver = RECEIVER.borrow_ref_mut(cs);
        receiver.insert(Receiver { pin, edges: Deque::new(), lost: 0 }).pin.listen(Event::AnyEdge);
    });

    let mut reader = SendReader::<MAX_DURATIONS>::new();
    let mut recorder = Recorder::<MAX_DURATIONS>::new();
    let mut next_climate_us = 0;
    loop {
        // 変化を取り出す前に時刻を読む。逆にすると、その間の変化を渡さずに idle を呼ぶことになる（Recorder の前提）
        let now_us = now_us();
        while let Some(edge) = pop_edge() {
            if let Some(recording) = recorder.edge(edge) {
                console.print(recording.into());
            }
        }
        if let Some(recording) = recorder.idle(now_us) {
            console.print(recording.into());
        }
        let lost = take_lost();
        if lost > 0 {
            console.print(Line::IrLost(lost));
        }
        if now_us >= next_climate_us {
            next_climate_us = now_us + CLIMATE_INTERVAL_US;
            console.print(match measure(&mut i2c) {
                Ok(climate) => Line::Env(climate),
                Err(e) => Line::EnvError(e),
            });
        }
        while let Some(byte) = console.read_byte() {
            match reader.push(byte) {
                Some(Ok(durations_us)) => console.print(match transmit(&mut transmitter, durations_us) {
                    Ok(()) => Line::Sent(durations_us.len()),
                    Err(_) => Line::SendError,
                }),
                Some(Err(InvalidSend)) => console.print(Line::InvalidSend),
                None => {}
            }
        }
    }
}

#[handler]
fn on_receiver_edge() {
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

fn measure(i2c: &mut I2c<'_, Blocking>) -> Result<Climate, SensorError> {
    let mut frame = [0; 6];
    i2c.write(SHT41_ADDRESS, &[SHT41_MEASURE_HIGH_PRECISION]).map_err(|_| SensorError::Bus)?;
    Delay::new().delay_millis(SHT41_MEASURE_MS);
    i2c.read(SHT41_ADDRESS, &mut frame).map_err(|_| SensorError::Bus)?;
    parse_measurement(frame).map_err(|_| SensorError::Crc)
}

/// 送り終えるまで待つ（エアコンの信号で約 0.4 秒）
fn transmit(channel: &mut TxChannel<'_, Blocking>, durations_us: &[u16]) -> Result<(), TxError> {
    let mut segments = segments(durations_us);
    let mut codes = Vec::<PulseCode, MAX_CODES>::new();
    while let Some(first) = segments.next() {
        // 区間が奇数個なら、最後のマークの後に短い消灯を入れる。長さ 0 は符号の列の終わりの印になる
        let second = segments.next().unwrap_or(Segment { level: Level::Space, us: first.us });
        // 数の上限は MAX_CODES の説明のとおり
        let _ = codes.push(PulseCode::new(led(first.level), first.us, led(second.level), second.us));
    }
    channel.transmit(&codes)
}

fn led(level: Level) -> gpio::Level {
    match level {
        Level::Mark => gpio::Level::High,
        Level::Space => gpio::Level::Low,
    }
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

/// PC が読んでいないときは、書き込みがタイムアウトして、その行を捨てる
struct Console {
    usb: UsbSerialJtag<'static, Blocking>,
    /// 前の行を途中で捨てたので、改行がまだ出ていない
    line_is_open: bool,
}

impl Console {
    /// 届いているバイトが無ければ、待たずに None
    fn read_byte(&mut self) -> Option<u8> {
        let mut byte = [0];
        matches!(self.usb.read_buffered(&mut byte), Ok(1)).then_some(byte[0])
    }

    fn print(&mut self, line: Line<'_>) {
        let separator = if self.line_is_open { "\n" } else { "" };
        let written = writeln!(self, "{separator}{line}").is_ok() && self.usb.flush().is_ok();
        self.line_is_open = !written;
    }
}

/// UsbSerialJtag の fmt::Write は、渡した文字列ごとに送信を待つ。
/// Line は数字を 1 つずつ渡すので、FIFO にためて 64 バイトずつ送り、待つのは行の終わりだけにする
impl Write for Console {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let mut rest = s.as_bytes();
        while !rest.is_empty() {
            // write は 1 バイト以上を書くか、タイムアウトの誤りを返す
            let written = self.usb.write(rest).map_err(|_| core::fmt::Error)?;
            rest = &rest[written..];
        }
        Ok(())
    }
}
