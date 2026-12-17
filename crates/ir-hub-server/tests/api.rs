//! HTTP API の仕様と、性質 A1、A2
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
        let store = Store::open(&dir.join("remotes.json")).unwrap();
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

    async fn send(&self, signal: Value) -> StatusCode {
        self.call("POST", "/send", Some(json!({ "signal": signal }))).await.0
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

#[tokio::test]
async fn a1_token() {
    let server = Server::new("a1");
    let (mut heard, _say) = server.connect(ID).await;
    let durations = json!({ "durations_us": [400] });
    for token in ["", "secre", "secret2"] {
        for (method, path, body) in [
            ("GET", "/hubs", None),
            ("GET", "/received", None),
            ("GET", "/remotes", None),
            ("GET", "/remotes/tv/buttons/on", None),
            ("PUT", "/remotes/tv/buttons/on", Some(durations.clone())),
            ("DELETE", "/remotes/tv/buttons/on", None),
            ("POST", "/send", Some(json!({ "signal": durations }))),
        ] {
            assert_eq!(server.request(token, method, path, body).await.0, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
    }
    assert!(heard.try_recv().is_err());
    assert_eq!(server.call("GET", "/remotes", None).await, (StatusCode::OK, json!({ "remotes": [] })));
    assert_eq!(server.request("", "GET", "/healthz", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn registers_a_received_signal_and_sends_it() {
    let server = Server::new("register");
    let (mut heard, say) = server.connect(ID).await;
    let signal = long_signal(3000);
    say.send(ir_line(&signal)).unwrap();

    let (status, body) = server.call("GET", "/received?wait=5", None).await;
    assert_eq!(status, StatusCode::OK);
    let id = body["received"][0]["id"].as_u64().unwrap();
    assert_eq!(body, json!({ "received": [{ "id": id, "hub": ID.to_string(), "count": signal.durations_us().len(), "same_as": [] }] }));
    assert_eq!(server.call("GET", &format!("/received?after={id}"), None).await.1, json!({ "received": [] }));

    // 照明、点灯
    let path = "/remotes/%E7%85%A7%E6%98%8E/buttons/%E7%82%B9%E7%81%AF";
    assert_eq!(server.call("PUT", path, Some(json!({ "received": id }))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(server.call("GET", path, None).await, (StatusCode::OK, json!({ "durations_us": signal.durations_us() })));
    let remotes = json!({ "remotes": [{ "name": "照明", "buttons": ["点灯"] }] });
    assert_eq!(server.call("GET", "/remotes", None).await.1, remotes);

    let button = json!({ "button": { "remote": "照明", "button": "点灯" } });
    assert_eq!(server.send(button.clone()).await, StatusCode::NO_CONTENT);
    assert_eq!(heard.recv().await.unwrap() + "\n", signal.send_line());

    assert_eq!(server.call("DELETE", path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(server.call("DELETE", path, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(server.call("GET", path, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(server.send(button).await, StatusCode::NOT_FOUND);
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn sends_nocria_with_the_current_time() {
    let server = Server::new("nocria");
    let (mut heard, _say) = server.connect(ID).await;
    for (command, expected) in [("heat 21.5 auto", "heat 21.5 auto 09:05"), ("dry-mild 26.0", "dry-mild 26.0 09:05"), ("stop", "stop")] {
        assert_eq!(server.send(json!({ "nocria": command })).await, StatusCode::NO_CONTENT);
        let signal = expected.parse::<ir::nocria::Command>().unwrap().frame().signal();
        let us: Vec<String> = signal.durations_us().iter().map(u32::to_string).collect();
        assert_eq!(heard.recv().await.unwrap(), format!("send {}", us.join(" ")));
    }
    for command in ["", "heat", "heat 21.4 auto", "heat 31.0 auto", "heat 21.5 auto 23:17", "stop 23:17"] {
        assert_eq!(server.send(json!({ "nocria": command })).await, StatusCode::UNPROCESSABLE_ENTITY, "{command}");
    }
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn chooses_the_hub() {
    let server = Server::new("choose");
    let signal = json!({ "durations_us": [400] });
    let to_other = || server.call("POST", "/send", Some(json!({ "hub": OTHER.to_string(), "signal": signal })));
    assert_eq!(server.send(signal.clone()).await, StatusCode::SERVICE_UNAVAILABLE);

    let (mut first, _say) = server.connect(ID).await;
    assert_eq!(server.send(signal.clone()).await, StatusCode::NO_CONTENT);
    assert_eq!(first.recv().await.unwrap(), "send 400");
    assert_eq!(to_other().await.0, StatusCode::SERVICE_UNAVAILABLE);

    let (mut second, _say) = server.connect(OTHER).await;
    assert_eq!(server.send(signal.clone()).await, StatusCode::CONFLICT);
    assert_eq!(to_other().await.0, StatusCode::NO_CONTENT);
    assert_eq!(second.recv().await.unwrap(), "send 400");
    assert!(first.try_recv().is_err());
}

#[tokio::test]
async fn hub_status() {
    let server = Server::new("status");
    let (_heard, say) = server.connect(ID).await;
    let id = ID.to_string();
    assert_eq!(server.call("GET", "/hubs", None).await.1, json!({ "hubs": [{ "id": id, "climate": null, "rssi": null }] }));
    say.send("env -0.05 48.07".into()).unwrap();
    say.send("rssi -52".into()).unwrap();
    while server.hubs.statuses()[0].rssi.is_none() {
        tokio::task::yield_now().await;
    }
    let body = server.call("GET", "/hubs", None).await.1;
    let at = body["hubs"][0]["climate"]["at"].as_u64().unwrap();
    assert!(at > 1_700_000_000_000);
    assert_eq!(body, json!({ "hubs": [{ "id": id, "climate": { "temperature": -0.05, "humidity": 48.07, "at": at }, "rssi": -52 }] }));
}

#[tokio::test]
async fn rejects_invalid_requests() {
    let server = Server::new("invalid");
    let (mut heard, _say) = server.connect(ID).await;
    let on = "/remotes/tv/buttons/on";
    for (method, path, body, expected) in [
        ("PUT", on, json!({ "received": 1 }), StatusCode::NOT_FOUND),
        ("PUT", on, json!({ "durations_us": [400, 400] }), StatusCode::UNPROCESSABLE_ENTITY),
        ("PUT", on, json!({ "durations_us": [0] }), StatusCode::UNPROCESSABLE_ENTITY),
        ("PUT", on, json!({}), StatusCode::UNPROCESSABLE_ENTITY),
        ("PUT", "/remotes/tv/buttons/%20on", json!({ "durations_us": [400] }), StatusCode::UNPROCESSABLE_ENTITY),
        ("POST", "/send", json!({ "signal": { "durations_us": [] } }), StatusCode::UNPROCESSABLE_ENTITY),
        ("POST", "/send", json!({ "hub": "xyz", "signal": { "durations_us": [400] } }), StatusCode::UNPROCESSABLE_ENTITY),
        ("POST", "/send", json!({ "signal": { "durations_us": [400] }, "huub": "020000000001" }), StatusCode::UNPROCESSABLE_ENTITY),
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
    assert_eq!(server.call("GET", "/remotes", None).await.1, json!({ "remotes": [] }));
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn a2_failed_write_changes_nothing() {
    let server = Server::new("a2");
    let durations = Some(json!({ "durations_us": [400] }));
    assert_eq!(server.call("PUT", "/remotes/tv/buttons/on", durations.clone()).await.0, StatusCode::NO_CONTENT);
    std::fs::remove_dir_all(&server.dir).unwrap();
    assert_eq!(server.call("PUT", "/remotes/tv/buttons/off", durations).await.0, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(server.call("GET", "/remotes", None).await.1, json!({ "remotes": [{ "name": "tv", "buttons": ["on"] }] }));
}
