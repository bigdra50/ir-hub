# ir-hub

Seeed Studio XIAO ESP32C3 で作る、赤外線リモコンのハブ。
リモコンの信号を受け取って記録し、同じ信号を送る。
温湿度も測る。

## Hardware

### Parts

| 部品 | 数 |
| --- | --- |
| [XIAO ESP32C3](https://akizukidenshi.com/catalog/g/g117454/) | 1 |
| [赤外線 LED](https://akizukidenshi.com/catalog/g/g112612/) | 2 |
| [トランジスタ SS8050](https://akizukidenshi.com/catalog/g/g130382/) | 1 |
| [赤外線受信モジュール（38 kHz）](https://akizukidenshi.com/catalog/g/g104659/) | 1 |
| [温湿度センサー SHT41 のモジュール](https://akizukidenshi.com/catalog/g/g131500/) | 1 |
| 抵抗 27 Ω | 1 |
| 抵抗 1 kΩ | 1 |

### Wiring

| XIAO | つなぐ先 |
| --- | --- |
| 5V | 赤外線 LED 2 個（直列）→ 27 Ω → SS8050 のコレクター |
| D2（GPIO4） | 1 kΩ → SS8050 のベース |
| D3（GPIO5） | 受信モジュールの OUT |
| D4（GPIO6） | SHT41 の SDA |
| D5（GPIO7） | SHT41 の SCL |
| 3V3 | 受信モジュールと SHT41 の電源 |
| GND | SS8050 のエミッター、受信モジュールと SHT41 の GND |

受信モジュールと SHT41 の電源を 5V につなぐと、信号が XIAO の入力の範囲を超える。

## Installation

[rustup](https://rustup.rs/) と [espflash](https://github.com/esp-rs/espflash) を使う。

```
cargo install espflash --locked
cd firmware
cargo run --release
```

XIAO への書き込みが終わると、そのままハブの出力を表示する。

## Usage

ハブは USB のシリアルで、1 件を 1 行の ASCII としてやり取りする。

### Output

| 行 | 意味 |
| --- | --- |
| `ir 3285 1597 437 …` | 受け取った信号。マークとスペースの長さ（µs）が交互に並ぶ |
| `ir-overflow` | 信号が長すぎて記録できなかった |
| `ir-lost 12` | 取りこぼした変化の数 |
| `env 24.31 48.07` | 温度（℃）と湿度（%）。10 秒ごと |
| `env-error bus`、`env-error crc` | 温湿度を測れなかった |
| `sent 531` | 送り終えた信号のマークとスペースの数 |
| `send-error` | 送信が途中で切れた |
| `invalid-send` | 受け取った行を信号として読めない |

### Sending

`send` に続けて、`ir` の行と同じ並びの長さを書く。

```
send 3285 1597 437 …
```

- 長さは 1〜65534 µs の整数で、個数は 2047 以下の奇数
- 搬送波は 38 kHz

記録した `ir` の行の先頭を `send` に変えると、同じ信号を送れる。

### Decoding

```
cargo run -p ir-hub-core --example decode < 記録したファイル
```

信号ごとに、推定したタイミングと、フレームの中身を 16 進で出す。

### Air conditioners

対応する機種は、信号を記録しなくても組み立てられる。

| 機種 | リモコン | モジュール |
| --- | --- | --- |
| 富士通ゼネラル nocria | AR-RLD1J | [`ir::nocria`](crates/ir/src/nocria.rs) |

```
$ cargo run -p ir-hub-core --example nocria -- heat 21.5 auto 23:17
send 3264 1632 408 408 …
```

| 命令 | 意味 |
| --- | --- |
| `cool 26.0 auto 23:17` | 冷房。16.0〜30.0 ℃ |
| `heat 21.5 4 23:17` | 暖房。16.0〜30.0 ℃ |
| `dry 26.0 23:17`、`dry-mild 26.0 23:17` | 除湿、ひかえめ除湿。18.0〜30.0 ℃ |
| `auto +0.5 4 23:17` | 自動。-2.0、…、-0.5、0.0、+0.5、…、+2.0 |
| `fan 1 23:17` | 送風 |
| `stop` | 停止 |

- 温度は 0.5 ℃ 刻み
- 風量は `auto` か、弱い順に `1`〜`4`
- 最後の時刻は、信号に入れる現在の時刻

## License

[Apache-2.0](LICENSE)
