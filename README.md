# ir-hub

Seeed Studio XIAO ESP32C3 で作る、赤外線リモコンのハブ。
リモコンの信号を受け取って記録し、同じ信号を送る。
温湿度も測る。
Wi-Fi でサーバーにつなぐと、部屋ごとにリモコンとエアコンを登録し、HTTP で操作できる。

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
target/release/ir-hub-server --hub-listen 0.0.0.0:8792 --api-listen 127.0.0.1:8793 --home home.json
```

| 項目 | 値 |
| --- | --- |
| `--hub-listen` | ハブの接続を待つアドレス。ポートは `config.env` の `SERVER` に合わせる |
| `--api-listen` | HTTP API のアドレス |
| `--home` | 部屋、機器、信号を入れるファイル。無ければ作る |
| `IR_HUB_API_TOKEN` | HTTP API のトークン |

ハブとの通信も HTTP API も暗号化しない。
ハブとの通信には認証も無いので、信頼できる LAN の中で使う。

## Usage

部屋を作ってハブを割り当て、部屋の中に機器を加える。

```
api() { curl -sS -H "Authorization: Bearer $IR_HUB_API_TOKEN" "$@"; }
url=http://127.0.0.1:8793

# つながっているハブを調べ、部屋を作る
api $url/home
# {"hubs":[{"id":"020000abcdef","connected":true,"climate":{…},"rssi":-52}],"rooms":[]}
api $url/rooms -d '{"name": "寝室", "hub": "020000abcdef"}'
# {"id":1}

# 照明を加え、ハブの受信モジュールへ向けてリモコンのボタンを押し、受けた信号を登録する
api $url/rooms/1/devices -d '{"type": "remote", "appliance": "light", "name": "照明"}'
# {"id":2}
api "$url/received?wait=30"
# {"received":[{"count":67,"hub":"020000abcdef","id":1797523304063,"same_as":[]}]}
api $url/devices/2/buttons -d '{"label": {"function": "on"}, "signal": {"received": 1797523304063}}'
# {"id":3}
api -X POST $url/devices/2/buttons/3/press

# エアコンを加え、設定を送る
api $url/rooms/1/devices -d '{"type": "aircon", "name": "エアコン", "model": "fujitsu-ar-rld1j"}'
# {"id":4}
api -X PUT $url/devices/4/setting -d '{"power": "on", "mode": "heat", "temperature": 21.5, "fan": "auto"}'
```

同じボタンをもう一度押し、`same_as` に 1 回目の `id` が入れば、ノイズの無い信号を受けている。

### HTTP API

`/healthz` のほかは、`Authorization: Bearer <IR_HUB_API_TOKEN>` が要る。
誤りは `{"error": "…"}` で返す。

| メソッドとパス | 内容 |
| --- | --- |
| `GET /healthz` | 動いていれば 200 |
| `GET /home` | 部屋、機器、ボタンと、ハブの状態 |
| `POST /rooms`、`PUT /rooms/{room}` | 部屋を作る、変える。`{"name", "hub"}`。ハブが無ければ `"hub": null` |
| `DELETE /rooms/{room}` | 部屋を消す。機器が残っていれば 409 |
| `POST /rooms/{room}/devices` | 機器を加える。`{"type": "remote", "appliance", "name"}` か `{"type": "aircon", "name", "model"}` |
| `PUT /devices/{device}` | 名前、部屋、お気に入りを変える。`{"name", "room", "favorite"}` |
| `DELETE /devices/{device}` | 機器を、登録したボタンとともに消す |
| `PUT /devices/{device}/setting` | [エアコンの設定](#air-conditioners)を送る |
| `POST /devices/{device}/buttons` | [リモコン](#remotes)にボタンを登録する。`{"label", "signal"}` |
| `GET /devices/{device}/buttons/{button}` | ボタンの働きと信号。`{"label", "durations_us"}` |
| `PUT /devices/{device}/buttons/{button}` | `{"label", "signal"}`。`signal` を省くと、`label` だけを変える |
| `DELETE /devices/{device}/buttons/{button}` | ボタンを消す |
| `POST /devices/{device}/buttons/{button}/press` | ボタンの信号を送る |
| `GET /received?after=0&wait=0` | 受けた信号のうち、`id` が `after` より大きいもの。無ければ `wait` 秒（30 まで）待つ |
| `GET /catalog` | リモコンの種類と働き、対応するエアコンの機種と選べる設定 |
| `POST /hubs/{hub}/send` | 登録せずに信号を送る。`{"durations_us": […]}` |

- 作ったときの応答は 201 と `{"id": 1}`。番号は、消しても使い回さない
- `signal` は `{"received": id}` か `{"durations_us": [3285, 1597, 437]}`
- 名前は 40 文字まで。部屋どうし、同じ部屋の機器どうしで重ならない
- ハブは、1 つの部屋にだけ割り当てる
- 信号は、機器のある部屋のハブから送る。応答は、送り終えてから返す
- `at` は UNIX 時刻のミリ秒
- `/received` に残るのは、新しいほうから 50 件。サーバーを止めると消える
- 11 個より短い信号と、ハブが自分で送った信号は、`/received` に出ない

| 状態コード | 意味 |
| --- | --- |
| 404 | 部屋、機器、ボタン、受けた信号が無い |
| 409 | 名前、`label`、ハブのどれかが使われている、部屋にハブを割り当てていない、機器の種類が違う |
| 422 | 本文を読めない、その種類に無い働き、その機種で送れない設定 |
| 502 | ハブが送れなかったか、途中で切れた |
| 503 | ハブがつながっていないか、待っている送信が多すぎる |
| 504 | ハブから返事が無い |

### Remotes

リモコンのボタンは、受けた信号を登録して使う。
ボタンの `label` は、種類ごとに決まった働き `{"function": "on"}` か、自由な名前 `{"name": "おやすみ"}`。

| `appliance` | 機器 | 働き |
| --- | --- | --- |
| `light` | 照明 | `on` `off` `power` `full` `night` `brighter` `dimmer` `cooler` `warmer` |
| `tv` | テレビ | `power` `volume-up` `volume-down` `mute` `channel-up` `channel-down` `input` `digit1`〜`digit12` `up` `down` `left` `right` `ok` `back` `home` `menu` |
| `aircon` | エアコン | `on` `off` `power` `temperature-up` `temperature-down` `heat` `cool` `dry` |
| `fan` | 扇風機 | `on` `off` `power` `speed-up` `speed-down` `swing` `timer` |
| `audio` | オーディオ | `power` `volume-up` `volume-down` `mute` `play` `pause` `stop` `previous` `next` `rewind` `fast-forward` `input` |
| `other` | そのほか | `on` `off` `power` |

- `power` は、押すたびに入と切が替わるボタン
- 同じ機器のボタンどうしで、`label` は重ならない
- `/home` のリモコンの `last` は、最後に送ったボタンと時刻。付属のリモコンでの操作は反映されない

### Air conditioners

対応する機種は、信号を記録しなくても設定を送れる。
ほかの機種は、`appliance` が `aircon` のリモコンとして登録する。

| `model` | 機種 | モジュール |
| --- | --- | --- |
| `fujitsu-ar-rld1j` | 富士通ゼネラル nocria（リモコン AR-RLD1J） | [`ir::nocria`](crates/ir/src/nocria.rs) |

設定は `{"power": "off"}` か、次の項目を持つ `{"power": "on", …}`。

| 項目 | 値 |
| --- | --- |
| `mode` | `heat`、`cool`、`dry`、`dry-mild`（ひかえめ除湿）、`auto`、`fan` |
| `temperature` | ℃。`kind` が `offset` の運転では、エアコンが決める温度からのずらし |
| `fan` | `auto` か、弱い順に `1`、`2`… |

選べる運転、温度、風量は機種ごとに違い、`/catalog` の `aircon_models` が返す。

```
{"id": "fujitsu-ar-rld1j", "name": "…", "modes": [
  {"mode": "heat", "temperature": {"kind": "setpoint", "min": 16, "max": 30, "step": 0.5, "initial": 22}, "fans": ["auto", "1", "2", "3", "4"]},
  {"mode": "dry", "temperature": {"kind": "setpoint", "min": 18, "max": 30, "step": 0.5, "initial": 26}, "fans": []},
  {"mode": "fan", "temperature": null, "fans": ["auto", "1", "2", "3", "4"]}, …]}
```

- `temperature` が `null` の運転と、`fans` が空の運転では、その項目を書かない
- `/home` のエアコンの `last` は最後に送った設定、`runs` は運転ごとに最後に送った設定（新しい順）。付属のリモコンでの操作は反映されない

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

### Encoding

エアコンの命令から信号を作る。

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

## Development

```
cargo test --workspace
```

純粋関数と、信号の記録と送信の状態機械は、[Kani](https://model-checking.github.io/kani/) で証明する。
Kani は Linux と macOS で動く。

```
cargo kani
```

サーバーとハブの接続の手順は、[TLA+](https://github.com/tlaplus/tlaplus) の TLC で全状態を調べる。

```
cd specs
java -cp tla2tools.jar tlc2.TLC HubSession
```

性質の一覧は、各クレートの `lib.rs` と [`nocria.rs`](crates/ir/src/nocria.rs) の先頭にある。

## License

[Apache-2.0](LICENSE)
