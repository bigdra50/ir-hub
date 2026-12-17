//! 操作のための HTTP API。仕様は README の HTTP API
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ir::nocria::{Clock, Command, Operation, Run};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{HubId, Hubs, Name, Remote, SendFailure, SendableSignal, Store};

const MAX_WAIT_SECS: u64 = 30;

pub struct App {
    hubs: Arc<Hubs>,
    store: Mutex<Store>,
    token: String,
    clock: Box<dyn Fn() -> Clock + Send + Sync>,
}

impl App {
    /// clock は、エアコンの信号に入れる現在の時刻
    pub fn new(hubs: Arc<Hubs>, store: Store, token: String, clock: impl Fn() -> Clock + Send + Sync + 'static) -> App {
        App { hubs, store: Mutex::new(store), token, clock: Box::new(clock) }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().expect("ロックしたまま panic する処理は無い")
    }
}

pub fn router(app: App) -> Router {
    let app = Arc::new(app);
    Router::new()
        .route("/hubs", get(hubs))
        .route("/received", get(received))
        .route("/remotes", get(remotes))
        .route("/remotes/{remote}/buttons/{button}", get(button).put(put_button).delete(delete_button))
        .route("/send", post(send))
        .layer(middleware::from_fn_with_state(Arc::clone(&app), authorize))
        .route("/healthz", get(|| async { "ok\n" }))
        .with_state(app)
}

struct ApiError(StatusCode, String);

impl ApiError {
    fn invalid(message: impl ToString) -> ApiError {
        ApiError(StatusCode::UNPROCESSABLE_ENTITY, message.to_string())
    }

    fn not_found(message: impl ToString) -> ApiError {
        ApiError(StatusCode::NOT_FOUND, message.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<SendFailure> for ApiError {
    fn from(failure: SendFailure) -> ApiError {
        let status = match failure {
            SendFailure::NotConnected | SendFailure::Busy => StatusCode::SERVICE_UNAVAILABLE,
            SendFailure::NoReply => StatusCode::GATEWAY_TIMEOUT,
            SendFailure::Interrupted | SendFailure::Rejected | SendFailure::Disconnected => StatusCode::BAD_GATEWAY,
        };
        ApiError(status, failure.to_string())
    }
}

async fn authorize(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let token = request.headers().get(header::AUTHORIZATION).and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    if token.is_some_and(|token| constant_time_eq(token, app.token.as_bytes())) {
        next.run(request).await
    } else {
        ApiError(StatusCode::UNAUTHORIZED, "トークンが違う".into()).into_response()
    }
}

/// 長さの違いは漏れるが、内容は比較の時間から漏らさない
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |differences, (x, y)| differences | (x ^ y)) == 0
}

fn parse_body<T: DeserializeOwned>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|e| ApiError::invalid(format!("本文を読めない（{e}）")))
}

async fn hubs(State(app): State<Arc<App>>) -> Json<Value> {
    let hubs: Vec<Value> = app
        .hubs
        .statuses()
        .into_iter()
        .map(|hub| {
            let climate = hub.climate.map(|measured| {
                let climate = measured.climate;
                json!({
                    "temperature": f64::from(climate.centi_celsius) / 100.0,
                    "humidity": f64::from(climate.centi_percent) / 100.0,
                    "at": measured.at_ms,
                })
            });
            json!({ "id": hub.id, "climate": climate, "rssi": hub.rssi })
        })
        .collect();
    Json(json!({ "hubs": hubs }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceivedQuery {
    #[serde(default)]
    after: u64,
    #[serde(default)]
    wait: u64,
}

async fn received(State(app): State<Arc<App>>, query: Result<Query<ReceivedQuery>, QueryRejection>) -> Result<Json<Value>, ApiError> {
    let Query(ReceivedQuery { after, wait }) = query.map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.body_text()))?;
    if wait > MAX_WAIT_SECS {
        return Err(ApiError(StatusCode::BAD_REQUEST, format!("wait は 0〜{MAX_WAIT_SECS} 秒")));
    }
    app.hubs.wait_received(after, Duration::from_secs(wait)).await;
    let received: Vec<Value> = app
        .hubs
        .received_after(after)
        .into_iter()
        .map(|(received, same_as)| json!({ "id": received.id, "hub": received.hub, "count": received.signal.durations_us().len(), "same_as": same_as }))
        .collect();
    Ok(Json(json!({ "received": received })))
}

async fn remotes(State(app): State<Arc<App>>) -> Json<Value> {
    let summary = |remote: &Remote| {
        let buttons: Vec<&Name> = remote.buttons().iter().map(|button| button.name()).collect();
        json!({ "name": remote.name(), "buttons": buttons })
    };
    let remotes: Vec<Value> = app.store().remotes().iter().map(summary).collect();
    Json(json!({ "remotes": remotes }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ButtonKey {
    remote: Name,
    button: Name,
}

impl ButtonKey {
    fn from_path((remote, button): (String, String)) -> Result<ButtonKey, ApiError> {
        Ok(ButtonKey { remote: remote.parse().map_err(ApiError::invalid)?, button: button.parse().map_err(ApiError::invalid)? })
    }

    fn not_found(&self) -> ApiError {
        ApiError::not_found(format!("リモコン {} のボタン {} は登録されていない", self.remote, self.button))
    }
}

async fn button(State(app): State<Arc<App>>, Path(path): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let key = ButtonKey::from_path(path)?;
    let store = app.store();
    let signal = store.remotes().get(&key.remote, &key.button).ok_or_else(|| key.not_found())?;
    Ok(Json(json!({ "durations_us": signal })))
}

/// 登録する信号
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum NewSignal {
    /// /received の番号
    Received(u64),
    DurationsUs(SendableSignal),
}

async fn put_button(State(app): State<Arc<App>>, Path(path): Path<(String, String)>, body: Bytes) -> Result<StatusCode, ApiError> {
    let key = ButtonKey::from_path(path)?;
    let signal = match parse_body(&body)? {
        NewSignal::Received(id) => app.hubs.received(id).ok_or_else(|| ApiError::not_found(format!("受けた信号 {id} は残っていない")))?,
        NewSignal::DurationsUs(signal) => signal,
    };
    let mut store = app.store();
    let remotes = store.remotes().put(&key.remote, &key.button, signal);
    save(&mut store, remotes)
}

async fn delete_button(State(app): State<Arc<App>>, Path(path): Path<(String, String)>) -> Result<StatusCode, ApiError> {
    let key = ButtonKey::from_path(path)?;
    let mut store = app.store();
    let remotes = store.remotes().remove(&key.remote, &key.button).ok_or_else(|| key.not_found())?;
    save(&mut store, remotes)
}

fn save(store: &mut Store, remotes: crate::Remotes) -> Result<StatusCode, ApiError> {
    store.save(remotes).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("ファイルに書けない（{e}）")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendRequest {
    hub: Option<HubId>,
    signal: SignalToSend,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SignalToSend {
    Button(ButtonKey),
    /// 時刻を除いた命令
    Nocria(String),
    DurationsUs(SendableSignal),
}

async fn send(State(app): State<Arc<App>>, body: Bytes) -> Result<StatusCode, ApiError> {
    let SendRequest { hub, signal } = parse_body(&body)?;
    let signal = match signal {
        SignalToSend::Button(key) => app.store().remotes().get(&key.remote, &key.button).cloned().ok_or_else(|| key.not_found())?,
        SignalToSend::Nocria(text) => nocria(&text, (app.clock)())?,
        SignalToSend::DurationsUs(signal) => signal,
    };
    let hub = match hub {
        Some(hub) => hub,
        None => only_hub(&app.hubs)?,
    };
    app.hubs.send(hub, signal).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn nocria(text: &str, clock: Clock) -> Result<SendableSignal, ApiError> {
    let command = match text {
        "stop" => Command::Stop,
        _ => {
            let operation: Operation = text.parse().map_err(|_| ApiError::invalid(format!("nocria の命令として読めない: {text:?}")))?;
            Command::Run(Run { operation, clock })
        }
    };
    SendableSignal::try_from(&command.frame().signal()).map_err(ApiError::invalid)
}

fn only_hub(hubs: &Hubs) -> Result<HubId, ApiError> {
    match hubs.statuses()[..] {
        [] => Err(SendFailure::NotConnected.into()),
        [hub] => Ok(hub.id),
        _ => Err(ApiError(StatusCode::CONFLICT, "ハブが 2 つ以上つながっているので、hub を指定する".into())),
    }
}
