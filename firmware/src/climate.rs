//! 温湿度センサー SHT41

use embassy_time::{Duration, Ticker, Timer};
use esp_hal::{i2c::master::I2c, Blocking};
use ir_hub_core::{parse_measurement, Climate, Line, SensorError};

use crate::output::broadcast;

const INTERVAL: Duration = Duration::from_secs(10);

const ADDRESS: u8 = 0x44;
const MEASURE_HIGH_PRECISION: u8 = 0xFD;
/// データシートの最長は 8.3 ms
const MEASURE_TIME: Duration = Duration::from_millis(10);

#[embassy_executor::task]
pub async fn report(mut i2c: I2c<'static, Blocking>) {
    let mut ticker = Ticker::every(INTERVAL);
    loop {
        broadcast(&match measure(&mut i2c).await {
            Ok(climate) => Line::Env(climate),
            Err(e) => Line::EnvError(e),
        });
        ticker.next().await;
    }
}

/// I2C の通信そのものは 1 ms ほどなので、終わるまで待つ
async fn measure(i2c: &mut I2c<'_, Blocking>) -> Result<Climate, SensorError> {
    let mut frame = [0; 6];
    i2c.write(ADDRESS, &[MEASURE_HIGH_PRECISION]).map_err(|_| SensorError::Bus)?;
    Timer::after(MEASURE_TIME).await;
    i2c.read(ADDRESS, &mut frame).map_err(|_| SensorError::Bus)?;
    parse_measurement(frame).map_err(|_| SensorError::Crc)
}
