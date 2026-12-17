//! 赤外線ハブ（XIAO ESP32C3）のファームウェア。信号は長さの列としてだけ扱い、機器の種類には関わらない。
//! 受信したリモコンの信号と、10 秒ごとの温湿度を、USB のシリアルとサーバーへ 1 件 1 行で出す。行の形は ir_hub_core::Line。
//! `send 3285 1597 437` のような行を受け取ると、その長さの信号を赤外線で送る
#![no_std]
#![no_main]

mod climate;
mod network;
mod output;
mod receiver;
mod transmitter;
mod usb;

use embassy_executor::Spawner;
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{Input, InputConfig, Io, Pull},
    i2c::master::{Config as I2cConfig, I2c},
    ram,
    rmt::{Rmt, RmtConfig},
    rtc_cntl::{Rtc, RwdtStage, RwdtStageAction},
    time::{Duration, Rate},
    timer::timg::TimerGroup,
    usb::usb_serial_jtag::UsbSerialJtag,
    Async,
};
use ir_hub_core::NetworkConfig;
use static_cell::StaticCell;
use transmitter::{SharedTransmitter, Transmitter};

esp_bootloader_esp_idf::esp_app_desc!();

/// 知られている最長のエアコンの信号は約 850（日立の 424 ビット）。2 回続けて送られても収まる大きさにする
const MAX_DURATIONS: usize = 2047;

/// config.env が無ければ None
const NETWORK: Option<NetworkConfig<'static>> = include!(concat!(env!("OUT_DIR"), "/network.rs"));

const WATCHDOG_TIMEOUT: Duration = Duration::from_secs(10);

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    static RMT: StaticCell<Rmt<'static, Async>> = StaticCell::new();
    static TRANSMITTER: StaticCell<SharedTransmitter> = StaticCell::new();

    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    // Wi-Fi が使う。前の 64 KB は、起動した後に空くブートローダーの領域
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 36 * 1024);
    esp_rtos::start(TimerGroup::new(peripherals.TIMG0).timer0);

    let rmt = RMT.init(Rmt::new(peripherals.RMT, RmtConfig::default()).unwrap().into_async());
    // 2 つのチャンネルのメモリーを使い、符号の補充が遅れてよい時間を延ばす
    let channel = rmt.async_tx_channel((peripherals.RMT_CH0, peripherals.RMT_CH1), transmitter::config()).unwrap();
    let transmitter = TRANSMITTER.init(SharedTransmitter::new(Transmitter::new(channel.with_pin(peripherals.GPIO4))));

    let usb = UsbSerialJtag::new(peripherals.USB_DEVICE, peripherals.GPIO19, peripherals.GPIO18, Default::default()).unwrap();
    let (usb_rx, usb_tx) = usb.into_async().split();

    let i2c = I2c::new(peripherals.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(100)))
        .unwrap()
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7);

    receiver::listen(Io::new(peripherals.IO_MUX), Input::new(peripherals.GPIO5, InputConfig::default().with_pull(Pull::Up)));

    let mut watchdog = Rtc::new(peripherals.RTC_TIMER).rwdt;
    watchdog.set_timeout(RwdtStage::Stage0, WATCHDOG_TIMEOUT);
    watchdog.set_stage_action(RwdtStage::Stage0, RwdtStageAction::ResetSystem);
    watchdog.enable();

    spawner.spawn(receiver::record(watchdog).unwrap());
    spawner.spawn(climate::report(i2c).unwrap());
    spawner.spawn(usb::read(usb_rx, transmitter).unwrap());
    spawner.spawn(usb::write(usb_tx).unwrap());
    if let Some(config) = NETWORK {
        network::start(spawner, peripherals.WIFI, config, transmitter);
    }
}

/// panic の内容を USB へ出した後に、esp-backtrace が呼ぶ。止まったままにせず再起動する
#[no_mangle]
extern "Rust" fn custom_halt() -> ! {
    esp_hal::system::software_reset()
}
