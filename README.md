# ir-hub

Seeed Studio XIAO ESP32C3 で作る、赤外線リモコンのハブ。
リモコンの信号を受け取って記録し、同じ信号を送る。
温湿度も測る。
Wi-Fi でサーバーにつなぐと、信号をボタンとして登録し、HTTP で送れる。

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

### Firmware

[rustup](https://rustup.rs/) と [espflash](https://github.com/esp-rs/espflash) を使う。

```
cargo install espflash --locked
cd firmware
```

Wi-Fi で使うときは、XIAO に付属のアンテナを付ける。
`config.env.example` を `config.env` という名前でコピーし、値を書き換える。
`config.env` が無ければ、USB だけで動くハブになる。
`.local` の名前は、大文字と小文字もサーバーのホスト名と同じに書く。

| 項目 | 値 |
| --- | --- |
| `WIFI_SSID` | 2.4 GHz の Wi-Fi の名前 |
| `WIFI_PASSWORD` | WPA2 のパスワード |
| `SERVER` | つなぎに行くサーバーの、名前か IPv4 アドレスと、ポート。`server.local:8792` のように書く |

```
cargo run --release
```

XIAO への書き込みが終わると、そのままハブの出力を表示する。
Wi-Fi のパスワードは、ビルドしたファームウェアの中に入る。

### Server

```
cargo build --release -p ir-hub-server
export IR_HUB_API_TOKEN=$(openssl rand -hex 32)
target/release/ir-hub-server --hub-listen 0.0.0.0:8792 --api-listen 127.0.0.1:8793 --remotes remotes.json
```

| 項目 | 値 |
| --- | --- |
| `--hub-listen` | ハブの接続を待つアドレス。ポートは `config.env` の `SERVER` に合わせる |
| `--api-listen` | HTTP API のアドレス |
| `--remotes` | 登録した信号を入れるファイル。無ければ作る |
| `IR_HUB_API_TOKEN` | HTTP API のトークン |

ハブとの通信も HTTP API も暗号化しない。
ハブとの通信には認証も無いので、信頼できる LAN の中で使う。

## Usage

```
api() { curl -sS -H "Authorization: Bearer $IR_HUB_API_TOKEN" "$@"; }

# リモコンのボタンを、ハブの受信モジュールへ向けて押す
api 'http://127.0.0.1:8793/received?wait=30'
# {"received":[{"count":67,"hub":"020000abcdef","id":1797523304063,"same_as":[]}]}

# 受けた信号を、リモコン light のボタン on として登録する
api -X PUT -d '{"received": 1797523304063}' http://127.0.0.1:8793/remotes/light/buttons/on

# 送る
api -d '{"signal": {"button": {"remote": "light", "button": "on"}}}' http://127.0.0.1:8793/send
api -d '{"signal": {"nocria": "heat 21.5 auto"}}' http://127.0.0.1:8793/send
```

同じボタンをもう一度押し、`same_as` に 1 回目の `id` が入れば、ノイズの無い信号を受けている。

### HTTP API

`/healthz` のほかは、`Authorization: Bearer <IR_HUB_API_TOKEN>` が要る。
誤りは `{"error": "…"}` で返す。

| メソッドとパス | 内容 |
| --- | --- |
| `GET /healthz` | 動いていれば 200 |
| `GET /hubs` | つながっているハブ。温度（℃）、湿度（%）、Wi-Fi の受信の強さ（dBm） |
| `GET /received?after=0&wait=0` | 受けた信号のうち、`id` が `after` より大きいもの。無ければ `wait` 秒（30 まで）待つ |
| `GET /remotes` | 登録したリモコンとボタンの名前 |
| `GET /remotes/{remote}/buttons/{button}` | 登録した信号。`{"durations_us": [3285, 1597, 437]}` |
| `PUT /remotes/{remote}/buttons/{button}` | 登録する。本文は `{"received": id}` か `{"durations_us": […]}` |
| `DELETE /remotes/{remote}/buttons/{button}` | 登録を消す |
| `POST /send` | 信号を送り、送り終えるまで待つ |

- `id` と `at` は UNIX 時刻のミリ秒
- `/received` に残るのは、新しいほうから 50 件。サーバーを止めると消える
- 11 個より短い信号と、ハブが自分で送った信号は、`/received` に出ない
- 名前は 40 文字まで

`POST /send` の本文は `{"hub": "020000abcdef", "signal": …}`。
つながっているハブが 1 つなら `hub` を省ける。

| `signal` | 送る信号 |
| --- | --- |
| `{"button": {"remote": "light", "button": "on"}}` | 登録したボタン |
| `{"nocria": "heat 21.5 auto"}` | [エアコンの命令](#air-conditioners)。時刻を除いて書く |
| `{"durations_us": [3285, 1597, 437]}` | マークとスペースの長さ |

| 状態コード | 意味 |
| --- | --- |
| 204 | 送り終えた |
| 404 | 登録されていない |
| 409 | ハブが 2 つ以上つながっているのに、`hub` が無い |
| 422 | 本文を読めない |
| 502 | ハブが送れなかったか、途中で切れた |
| 503 | ハブがつながっていないか、待っている送信が多すぎる |
| 504 | ハブから返事が無い |

### Hub protocol

ハブは USB のシリアルとサーバーへの TCP の接続で、1 件を 1 行の ASCII としてやり取りする。

- ハブが `SERVER` へ TCP でつなぎ、切れたら 5 秒後につなぎ直す
- つながると、ハブは最初に `hub` の行を送る

### Output

| 行 | 意味 |
| --- | --- |
| `ir 3285 1597 437 …` | 受け取った信号。マークとスペースの長さ（µs）が交互に並ぶ |
| `ir-overflow` | 信号が長すぎて記録できなかった |
| `ir-lost 12` | 取りこぼした変化の数 |
| `env 24.31 48.07` | 温度（℃）と湿度（%）。10 秒ごと |
| `env-error bus`、`env-error crc` | 温湿度を測れなかった |
| `hub 020000abcdef` | ハブの MAC アドレス。サーバーだけに出す |
| `link down`、`link wifi`、`link server` | 接続の状態。Wi-Fi が無い、Wi-Fi まで、サーバーまで |
| `link-error ap-not-found` | Wi-Fi のアクセスポイントが見つからない |
| `link-error auth` | Wi-Fi の認証の失敗。パスワードの違いなど |
| `link-error wifi` | そのほかの Wi-Fi の失敗 |
| `link-error dhcp` | IP アドレスを得られない |
| `link-error server-not-found` | サーバーの名前から IP アドレスを得られない |
| `link-error server` | サーバーにつなげない |
| `rssi -52` | Wi-Fi の受信の強さ（dBm）。60 秒ごと |

USB で PC が読んでいない間の行は捨てる。
途中で捨てた行は `!` で終わる。

`send` の行には、次のどれか 1 行を、送ってきた側だけに返す。

| 行 | 意味 |
| --- | --- |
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
- 続けて送ると、信号の間は 50 ms 以上あく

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
