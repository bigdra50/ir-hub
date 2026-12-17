//! HTTP API の仕様と、性質 A1〜A4
mod common;

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use common::*;
use http_body_util::BodyExt;
use ir_hub_server::api::{router, App};
use ir_hub_server::*;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::mpsc;
use tower::ServiceExt;

const TOKEN: &str = "secret";
const OTHER: HubId = HubId([2, 0, 0, 0, 0, 2]);

struct Server {
    api: Router,
    hubs: Arc<Hubs>,
    dir: PathBuf,
}

impl Server {
    fn new(test: &str) -> Server {
        let dir = std::env::temp_dir().join(format!("ir-hub-server-api-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hubs = Arc::new(Hubs::default());
        let store = Store::open(&dir.join("home.json")).unwrap();
        let api = router(App::new(Arc::clone(&hubs), store, TOKEN.into(), || ir::nocria::Clock::new(9, 5).unwrap()));
        Server { api, hubs, dir }
    }

    async fn request(&self, token: &str, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder().method(method).uri(path).header("authorization", format!("Bearer {token}"));
        let body = body.map_or(Body::empty(), |body| Body::from(body.to_string()));
        let response = self.api.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.request(TOKEN, method, path, body).await
    }

    /// 作ったものの番号
    async fn create(&self, path: &str, body: Value) -> u64 {
        let (status, created) = self.call("POST", path, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        created["id"].as_u64().unwrap()
    }

    async fn status(&self, method: &str, path: &str, body: Option<Value>) -> StatusCode {
        self.call(method, path, body).await.0
    }

    async fn rooms(&self) -> Value {
        self.call("GET", "/home", None).await.1["rooms"].take()
    }

    /// 受けた行を heard に渡し、sent を返すハブをつなぐ。say に渡した行もサーバーへ送る
    async fn connect(&self, id: HubId) -> (mpsc::UnboundedReceiver<String>, mpsc::UnboundedSender<String>) {
        let (hub, server) = tokio::io::duplex(64 * 1024);
        let hubs = Arc::clone(&self.hubs);
        tokio::spawn(async move { serve_hub(server, &hubs).await });
        let (heard_tx, heard) = mpsc::unbounded_channel();
        let (say, say_rx) = mpsc::unbounded_channel();
        say.send(format!("hub {id}")).unwrap();
        tokio::spawn(run_hub(hub, heard_tx, say_rx));
        while !self.hubs.statuses().iter().any(|status| status.id == id) {
            tokio::task::yield_now().await;
        }
        (heard, say)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn run_hub(hub: DuplexStream, heard: mpsc::UnboundedSender<String>, mut say: mpsc::UnboundedReceiver<String>) {
    let (reader, mut writer) = tokio::io::split(hub);
    let mut lines = BufReader::new(reader).lines();
    loop {
        let reply = tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { return };
                let count = line.split(' ').count() - 1;
                let _ = heard.send(line);
                format!("sent {count}\n")
            }
            line = say.recv() => {
                let Some(line) = line else { return };
                format!("{line}\n")
            }
        };
        writer.write_all(reply.as_bytes()).await.unwrap();
    }
}

fn send_line(command: &str) -> String {
    let signal = command.parse::<ir::nocria::Command>().unwrap().frame().signal();
    let us: Vec<String> = signal.durations_us().iter().map(u32::to_string).collect();
    format!("send {}", us.join(" "))
}

fn durations(us: u16) -> Value {
    json!({ "durations_us": [us] })
}

#[tokio::test]
async fn a1_token() {
    let server = Server::new("a1");
    let (mut heard, _say) = server.connect(ID).await;
    let hub = ID.to_string();
    let room = server.create("/rooms", json!({ "name": "寝室", "hub": hub })).await;
    let device = server.create(&format!("/rooms/{room}/devices"), json!({ "type": "remote", "appliance": "light", "name": "照明" })).await;
    let button = server.create(&format!("/devices/{device}/buttons"), json!({ "label": { "function": "on" }, "signal": durations(400) })).await;
    let aircon = server.create(&format!("/rooms/{room}/devices"), json!({ "type": "aircon", "name": "エアコン", "model": "fujitsu-ar-rld1j" })).await;
    let before = server.rooms().await;
    let (room, device, aircon) = (format!("/rooms/{room}"), format!("/devices/{device}"), format!("/devices/{aircon}"));
    let button = format!("{device}/buttons/{button}");
    for token in ["", "secre", "secret2"] {
        for (method, path, body) in [
            ("GET", "/home", None),
            ("GET", "/catalog", None),
            ("GET", "/received", None),
            ("POST", "/rooms", Some(json!({ "name": "居間", "hub": null }))),
            ("PUT", &room, Some(json!({ "name": "居間", "hub": null }))),
            ("DELETE", &room, None),
            ("POST", &format!("{room}/devices"), Some(json!({ "type": "remote", "appliance": "tv", "name": "TV" }))),
            ("PUT", &device, Some(json!({ "name": "TV", "room": 1, "favorite": true }))),
            ("DELETE", &device, None),
            ("PUT", &format!("{aircon}/setting"), Some(json!({ "power": "off" }))),
            ("POST", &format!("{device}/buttons"), Some(json!({ "label": { "function": "off" }, "signal": durations(400) }))),
            ("GET", &button, None),
            ("PUT", &button, Some(json!({ "label": { "function": "off" } }))),
            ("DELETE", &button, None),
            ("POST", &format!("{button}/press"), None),
            ("POST", &format!("/hubs/{hub}/send"), Some(durations(400))),
        ] {
            assert_eq!(server.request(token, method, path, body).await.0, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
    }
    assert!(heard.try_recv().is_err());
    assert_eq!(server.rooms().await, before);
    assert_eq!(server.request("", "GET", "/healthz", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn registers_a_received_signal_and_sends_it() {
    let server = Server::new("register");
    let (mut heard, say) = server.connect(ID).await;
    let hub = ID.to_string();
    let signal = long_signal(3000);
    say.send(ir_line(&signal)).unwrap();

    let (status, body) = server.call("GET", "/received?wait=5", None).await;
    assert_eq!(status, StatusCode::OK);
    let id = body["received"][0]["id"].as_u64().unwrap();
    assert_eq!(body, json!({ "received": [{ "id": id, "hub": hub, "count": signal.durations_us().len(), "same_as": [] }] }));
    assert_eq!(server.call("GET", &format!("/received?after={id}"), None).await.1, json!({ "received": [] }));

    let room = server.create("/rooms", json!({ "name": "寝室", "hub": hub })).await;
    let device = server.create(&format!("/rooms/{room}/devices"), json!({ "type": "remote", "appliance": "light", "name": "照明" })).await;
    let on = json!({ "function": "on" });
    let button = server.create(&format!("/devices/{device}/buttons"), json!({ "label": on, "signal": { "received": id } })).await;
    let path = format!("/devices/{device}/buttons/{button}");
    assert_eq!(server.call("GET", &path, None).await, (StatusCode::OK, json!({ "label": on, "durations_us": signal.durations_us() })));
    let state = |label: &Value, last: Value| {
        let buttons = json!([{ "id": button, "label": label }]);
        json!({ "id": device, "name": "照明", "favorite": false, "type": "remote", "appliance": "light", "buttons": buttons, "last": last })
    };
    assert_eq!(server.rooms().await, json!([{ "id": room, "name": "寝室", "hub": hub, "devices": [state(&on, Value::Null)] }]));

    assert_eq!(server.status("POST", &format!("{path}/press"), None).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap() + "\n", signal.send_line());
    let last = server.rooms().await[0]["devices"][0]["last"].take();
    assert_eq!(last["button"], button);
    assert!(last["at"].as_u64().unwrap() > 1_700_000_000_000);

    // 信号を省くと、働きか名前だけが変わる
    let theater = json!({ "name": "シアター" });
    assert_eq!(server.status("PUT", &path, Some(json!({ "label": theater }))).await, StatusCode::NO_CONTENT);
    assert_eq!(server.rooms().await[0]["devices"][0], state(&theater, last));
    assert_eq!(server.call("GET", &path, None).await.1["durations_us"], json!(signal.durations_us()));
    assert_eq!(server.status("PUT", &path, Some(json!({ "label": theater, "signal": durations(500) }))).await, StatusCode::NO_CONTENT);
    assert_eq!(server.status("POST", &format!("{path}/press"), None).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap(), "send 500");

    assert_eq!(server.status("DELETE", &path, None).await, StatusCode::NO_CONTENT);
    for (method, path) in [("DELETE", path.clone()), ("GET", path.clone()), ("POST", format!("{path}/press"))] {
        assert_eq!(server.status(method, &path, None).await, StatusCode::NOT_FOUND, "{method} {path}");
    }
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn sends_settings_to_an_aircon() {
    let server = Server::new("aircon");
    let (mut heard, _say) = server.connect(ID).await;
    let room = server.create("/rooms", json!({ "name": "寝室", "hub": ID.to_string() })).await;
    let models = server.call("GET", "/catalog", None).await.1["aircon_models"].take();
    assert_eq!(models[0]["id"], "fujitsu-ar-rld1j");
    let setpoint = json!({ "kind": "setpoint", "min": 16.0, "max": 30.0, "step": 0.5, "initial": 22.0 });
    assert_eq!(models[0]["modes"][0], json!({ "mode": "heat", "temperature": setpoint, "fans": ["auto", "1", "2", "3", "4"] }));
    let device = server.create(&format!("/rooms/{room}/devices"), json!({ "type": "aircon", "name": "エアコン", "model": models[0]["id"] })).await;
    let path = format!("/devices/{device}/setting");
    let state = || async { server.rooms().await[0]["devices"][0].take() };
    assert_eq!(state().await, json!({ "id": device, "name": "エアコン", "favorite": false, "type": "aircon", "model": "fujitsu-ar-rld1j", "runs": [], "last": null }));

    let heat = json!({ "power": "on", "mode": "heat", "temperature": 21.5, "fan": "auto" });
    assert_eq!(server.status("PUT", &path, Some(heat.clone())).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap(), send_line("heat 21.5 auto 09:05"));
    assert_eq!(state().await["last"]["setting"], heat);
    assert!(state().await["last"]["at"].as_u64().unwrap() > 1_700_000_000_000);

    assert_eq!(server.status("PUT", &path, Some(json!({ "power": "off" }))).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap(), send_line("stop"));
    let sent = state().await;
    assert_eq!(sent["last"]["setting"], json!({ "power": "off" }));
    assert_eq!(sent["runs"], json!([{ "mode": "heat", "temperature": 21.5, "fan": "auto" }]));

    for invalid in [
        json!({}),
        json!({ "power": "on", "mode": "heat", "temperature": 21.4, "fan": "auto" }),
        json!({ "power": "on", "mode": "heat", "temperature": 31, "fan": "auto" }),
        json!({ "power": "on", "mode": "heat", "temperature": 21.5 }),
        json!({ "power": "on", "mode": "dry", "temperature": 26, "fan": "auto" }),
    ] {
        assert_eq!(server.status("PUT", &path, Some(invalid.clone())).await, StatusCode::UNPROCESSABLE_ENTITY, "{invalid}");
    }
    assert!(heard.try_recv().is_err());
    assert_eq!(state().await, sent);
}

#[tokio::test]
async fn a3_a4_sends_from_the_hub_of_the_room() {
    let server = Server::new("a3");
    let (mut first, _say) = server.connect(ID).await;
    let (mut second, second_say) = server.connect(OTHER).await;
    let bedroom = server.create("/rooms", json!({ "name": "寝室", "hub": ID.to_string() })).await;
    let living = server.create("/rooms", json!({ "name": "居間", "hub": OTHER.to_string() })).await;
    let empty = server.create("/rooms", json!({ "name": "書斎", "hub": null })).await;
    let device = server.create(&format!("/rooms/{bedroom}/devices"), json!({ "type": "aircon", "name": "エアコン", "model": "fujitsu-ar-rld1j" })).await;
    let move_to = |room: u64| server.call("PUT", format!("/devices/{device}").leak(), Some(json!({ "name": "エアコン", "room": room, "favorite": false })));
    let off = || server.call("PUT", format!("/devices/{device}/setting").leak(), Some(json!({ "power": "off" })));

    assert_eq!(off().await.0, StatusCode::NO_CONTENT);
    assert_eq!(first.recv().await.unwrap(), send_line("stop"));
    assert_eq!(move_to(living).await.0, StatusCode::NO_CONTENT);
    assert_eq!(off().await.0, StatusCode::NO_CONTENT);
    assert_eq!(second.recv().await.unwrap(), send_line("stop"));
    assert_eq!(move_to(empty).await.0, StatusCode::NO_CONTENT);
    let before = server.rooms().await;
    assert_eq!(off().await.0, StatusCode::CONFLICT);
    assert_eq!(server.rooms().await, before);

    // ハブが切れていれば送れず、設定も変わらない
    assert_eq!(move_to(living).await.0, StatusCode::NO_CONTENT);
    drop(second_say);
    while server.hubs.statuses().len() > 1 {
        tokio::task::yield_now().await;
    }
    let remote = server.create(&format!("/rooms/{living}/devices"), json!({ "type": "remote", "appliance": "other", "name": "ヒーター" })).await;
    let button = server.create(&format!("/devices/{remote}/buttons"), json!({ "label": { "function": "power" }, "signal": durations(400) })).await;
    let before = server.rooms().await;
    assert_eq!(off().await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(server.status("POST", &format!("/devices/{remote}/buttons/{button}/press"), None).await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(server.rooms().await, before);
    assert!(first.try_recv().is_err());
}

#[tokio::test]
async fn catalog_and_favorites() {
    let server = Server::new("catalog");
    let catalog = server.call("GET", "/catalog", None).await.1;
    assert_eq!(catalog["appliances"][0], json!({ "id": "light", "functions": ["on", "off", "power", "full", "night", "brighter", "dimmer", "cooler", "warmer"] }));
    assert_eq!(catalog["appliances"][1]["functions"][18], "digit12");

    let room = server.create("/rooms", json!({ "name": "寝室", "hub": null })).await;
    let device = server.create(&format!("/rooms/{room}/devices"), json!({ "type": "remote", "appliance": "light", "name": "照明" })).await;
    let favorite = json!({ "name": "照明", "room": room, "favorite": true });
    assert_eq!(server.status("PUT", &format!("/devices/{device}"), Some(favorite)).await, StatusCode::NO_CONTENT);
    assert_eq!(server.rooms().await[0]["devices"][0]["favorite"], true);
}

#[tokio::test]
async fn hubs_in_home() {
    let server = Server::new("hubs");
    let (_heard, say) = server.connect(ID).await;
    server.create("/rooms", json!({ "name": "寝室", "hub": ID.to_string() })).await;
    server.create("/rooms", json!({ "name": "居間", "hub": OTHER.to_string() })).await;
    let absent = json!({ "id": OTHER.to_string(), "connected": false, "climate": null, "rssi": null });
    let hubs = || async { server.call("GET", "/home", None).await.1["hubs"].take() };
    assert_eq!(hubs().await, json!([{ "id": ID.to_string(), "connected": true, "climate": null, "rssi": null }, absent]));
    say.send("env -0.05 48.07".into()).unwrap();
    say.send("rssi -52".into()).unwrap();
    while server.hubs.statuses()[0].rssi.is_none() {
        tokio::task::yield_now().await;
    }
    let hubs = hubs().await;
    let at = hubs[0]["climate"]["at"].as_u64().unwrap();
    assert!(at > 1_700_000_000_000);
    assert_eq!(hubs, json!([{ "id": ID.to_string(), "connected": true, "climate": { "temperature": -0.05, "humidity": 48.07, "at": at }, "rssi": -52 }, absent]));
}

#[tokio::test]
async fn sends_durations_to_a_hub() {
    let server = Server::new("durations");
    let (mut heard, _say) = server.connect(ID).await;
    assert_eq!(server.status("POST", &format!("/hubs/{ID}/send"), Some(durations(400))).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap(), "send 400");
    assert_eq!(server.status("POST", &format!("/hubs/{OTHER}/send"), Some(durations(400))).await, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn rejects_invalid_requests() {
    let server = Server::new("invalid");
    let (mut heard, _say) = server.connect(ID).await;
    let hub = ID.to_string();
    let room = server.create("/rooms", json!({ "name": "寝室", "hub": hub })).await;
    let devices = format!("/rooms/{room}/devices");
    let remote = server.create(&devices, json!({ "type": "remote", "appliance": "light", "name": "照明" })).await;
    let aircon = server.create(&devices, json!({ "type": "aircon", "name": "エアコン", "model": "fujitsu-ar-rld1j" })).await;
    let before = server.rooms().await;
    let buttons = format!("/devices/{remote}/buttons");
    const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
    for (method, path, body, expected) in [
        ("POST", "/rooms", json!({ "name": "寝室", "hub": null }), StatusCode::CONFLICT),
        ("POST", "/rooms", json!({ "name": "居間", "hub": hub }), StatusCode::CONFLICT),
        ("POST", "/rooms", json!({ "name": "居間" }), UNPROCESSABLE),
        ("POST", "/rooms", json!({ "name": " 居間", "hub": null }), UNPROCESSABLE),
        ("POST", "/rooms", json!({ "name": "居間", "hub": "xyz" }), UNPROCESSABLE),
        ("PUT", "/rooms/99", json!({ "name": "居間", "hub": null }), StatusCode::NOT_FOUND),
        ("PUT", "/rooms/x", json!({ "name": "居間", "hub": null }), StatusCode::NOT_FOUND),
        ("DELETE", &format!("/rooms/{room}"), json!(null), StatusCode::CONFLICT),
        ("POST", "/rooms/99/devices", json!({ "type": "remote", "appliance": "tv", "name": "TV" }), StatusCode::NOT_FOUND),
        ("POST", &devices, json!({ "type": "remote", "appliance": "light", "name": "照明" }), StatusCode::CONFLICT),
        ("POST", &devices, json!({ "type": "remote", "name": "TV" }), UNPROCESSABLE),
        ("POST", &devices, json!({ "type": "remote", "appliance": "x", "name": "TV" }), UNPROCESSABLE),
        ("PUT", &format!("/devices/{remote}"), json!({ "name": "照明", "room": room }), UNPROCESSABLE),
        ("POST", &devices, json!({ "type": "aircon", "name": "TV" }), UNPROCESSABLE),
        ("POST", &devices, json!({ "type": "aircon", "name": "TV", "model": "x" }), UNPROCESSABLE),
        ("POST", &devices, json!({ "type": "remote", "appliance": "tv", "name": "TV", "model": "fujitsu-ar-rld1j" }), UNPROCESSABLE),
        ("PUT", &format!("/devices/{remote}/setting"), json!({ "power": "off" }), StatusCode::CONFLICT),
        ("POST", &format!("/devices/{aircon}/buttons"), json!({ "label": { "function": "on" }, "signal": durations(400) }), StatusCode::CONFLICT),
        ("POST", &buttons, json!({ "label": { "function": "mute" }, "signal": durations(400) }), UNPROCESSABLE),
        ("POST", &buttons, json!({ "label": { "function": "x" }, "signal": durations(400) }), UNPROCESSABLE),
        ("POST", &buttons, json!({ "label": {}, "signal": durations(400) }), UNPROCESSABLE),
        ("POST", &buttons, json!({ "label": { "function": "on" }, "signal": { "received": 1 } }), StatusCode::NOT_FOUND),
        ("POST", &buttons, json!({ "label": { "function": "on" }, "signal": { "durations_us": [400, 400] } }), UNPROCESSABLE),
        ("POST", &buttons, json!({ "label": { "function": "on" }, "signal": durations(0) }), UNPROCESSABLE),
        ("POST", &buttons, json!({ "label": { "function": "on" } }), UNPROCESSABLE),
        ("POST", "/hubs/xyz/send", durations(400), StatusCode::NOT_FOUND),
        ("POST", &format!("/hubs/{hub}/send"), json!({ "durations_us": [] }), UNPROCESSABLE),
    ] {
        let (status, error) = server.call(method, path, Some(body.clone())).await;
        assert_eq!(status, expected, "{method} {path} {body}");
        assert!(error["error"].is_string());
    }
    for path in ["/received?wait=31", "/received?after=-1", "/received?wait=x"] {
        let (status, error) = server.call("GET", path, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert!(error["error"].is_string());
    }
    assert_eq!(server.rooms().await, before);
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn a2_failed_write_changes_nothing() {
    let server = Server::new("a2");
    server.create("/rooms", json!({ "name": "寝室", "hub": null })).await;
    let before = server.rooms().await;
    std::fs::remove_dir_all(&server.dir).unwrap();
    assert_eq!(server.status("POST", "/rooms", Some(json!({ "name": "居間", "hub": null }))).await, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(server.rooms().await, before);
}
