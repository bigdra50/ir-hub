//! 操作のための HTTP API。仕様は README の HTTP API
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use ir::nocria::Clock;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use crate::hubs::unix_ms;
use crate::{
    Appliance, ButtonId, Device, DeviceId, DeviceKind, Home, HomeError, HubId, HubStatus, Hubs, Label, Model, Name, NewDevice, Room, RoomId, SendFailure, SendableSignal,
    Setting, Store, UpdateError,
};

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

    fn update<T>(&self, change: impl FnOnce(&mut Home) -> Result<T, HomeError>) -> Result<T, ApiError> {
        Ok(self.store().update(change)?)
    }

    /// 部屋のハブから送り、送り終えてから、record で覚える（A4）
    async fn send(&self, hub: Option<HubId>, signal: SendableSignal, record: impl FnOnce(&mut Home) -> Result<(), HomeError>) -> Result<StatusCode, ApiError> {
        let hub = hub.ok_or_else(|| ApiError(StatusCode::CONFLICT, "部屋にハブを割り当てていない".into()))?;
        self.hubs.send(hub, signal).await?;
        match self.store().update(record) {
            // 送っている間に消されたものには、覚えることが無い
            Ok(()) | Err(UpdateError::Rejected(_)) => Ok(StatusCode::NO_CONTENT),
            Err(error) => Err(error.into()),
        }
    }
}

pub fn router(app: App) -> Router {
    let app = Arc::new(app);
    Router::new()
        .route("/home", get(home))
        .route("/catalog", get(catalog))
        .route("/rooms", post(add_room))
        .route("/rooms/{room}", put(update_room).delete(remove_room))
        .route("/rooms/{room}/devices", post(add_device))
        .route("/devices/{device}", put(update_device).delete(remove_device))
        .route("/devices/{device}/setting", put(send_setting))
        .route("/devices/{device}/buttons", post(add_button))
        .route("/devices/{device}/buttons/{button}", get(button).put(update_button).delete(remove_button))
        .route("/devices/{device}/buttons/{button}/press", post(press))
        .route("/received", get(received))
        .route("/hubs/{hub}/send", post(send_durations))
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

impl From<HomeError> for ApiError {
    fn from(error: HomeError) -> ApiError {
        let status = match error {
            HomeError::RoomNotFound(_) | HomeError::DeviceNotFound(_) | HomeError::ButtonNotFound(_) => StatusCode::NOT_FOUND,
            HomeError::NameTaken(_) | HomeError::LabelTaken(_) | HomeError::HubTaken(_) | HomeError::NotEmpty | HomeError::NotRemote | HomeError::NotAircon => {
                StatusCode::CONFLICT
            }
            HomeError::Unsupported(..) => StatusCode::UNPROCESSABLE_ENTITY,
        };
        ApiError(status, error.to_string())
    }
}

impl From<UpdateError> for ApiError {
    fn from(error: UpdateError) -> ApiError {
        match error {
            UpdateError::Rejected(error) => error.into(),
            UpdateError::Io(error) => ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("ファイルに書けない（{error}）")),
        }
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

/// パスの番号。axum の Path は、読めないときに JSON でない 400 を返す
struct Key<T>(T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Key<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Key<T>, ApiError> {
        Path::from_request_parts(parts, state).await.map(|Path(key)| Key(key)).map_err(|e| ApiError::not_found(e.body_text()))
    }
}

fn parse_body<T: DeserializeOwned>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|e| ApiError::invalid(format!("本文を読めない（{e}）")))
}

/// null は書けるが、省けない。省いたときに外してしまわないため
fn required<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

fn created(id: impl serde::Serialize) -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, Json(json!({ "id": id })))
}

/// 部屋と、つながっているか部屋に割り当てたハブ
async fn home(State(app): State<Arc<App>>) -> Json<Value> {
    let connected = app.hubs.statuses();
    let store = app.store();
    let rooms = store.home().rooms();
    let is_connected = |id: &HubId| connected.iter().any(|hub| hub.id == *id);
    let absent = rooms.iter().filter_map(Room::hub).filter(|id| !is_connected(id)).map(|id| json!({ "id": id, "connected": false, "climate": null, "rssi": null }));
    let hubs: Vec<Value> = connected.iter().map(hub_json).chain(absent).collect();
    let rooms: Vec<Value> = rooms.iter().map(room_json).collect();
    Json(json!({ "rooms": rooms, "hubs": hubs }))
}

fn hub_json(hub: &HubStatus) -> Value {
    let climate = hub.climate.map(|measured| {
        json!({
            "temperature": f64::from(measured.climate.centi_celsius) / 100.0,
            "humidity": f64::from(measured.climate.centi_percent) / 100.0,
            "at": measured.at_ms,
        })
    });
    json!({ "id": hub.id, "connected": true, "climate": climate, "rssi": hub.rssi })
}

fn room_json(room: &Room) -> Value {
    let devices: Vec<Value> = room.devices().iter().map(device_json).collect();
    json!({ "id": room.id(), "name": room.name(), "hub": room.hub(), "devices": devices })
}

/// 信号は長いので、一覧には含めない
fn device_json(device: &Device) -> Value {
    let (id, name, favorite) = (device.id(), device.name(), device.favorite());
    match device.kind() {
        DeviceKind::Remote(remote) => {
            let buttons: Vec<Value> = remote.buttons().iter().map(|button| json!({ "id": button.id(), "label": button.label() })).collect();
            json!({ "id": id, "name": name, "favorite": favorite, "type": "remote", "appliance": remote.appliance(), "buttons": buttons, "last": remote.last() })
        }
        DeviceKind::Aircon(aircon) => {
            json!({ "id": id, "name": name, "favorite": favorite, "type": "aircon", "model": aircon.model(), "runs": aircon.runs(), "last": aircon.last() })
        }
    }
}

/// 加えられる機器の種類
async fn catalog() -> Json<Value> {
    let appliances = Appliance::ALL.map(|appliance| json!({ "id": appliance, "functions": appliance.functions() }));
    let models = Model::ALL.map(|model| json!({ "id": model, "name": model.name(), "modes": model.modes() }));
    Json(json!({ "appliances": appliances, "aircon_models": models }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomBody {
    name: Name,
    #[serde(deserialize_with = "required")]
    hub: Option<HubId>,
}

async fn add_room(State(app): State<Arc<App>>, body: Bytes) -> Result<impl IntoResponse, ApiError> {
    let RoomBody { name, hub } = parse_body(&body)?;
    app.update(|home| home.add_room(name, hub)).map(created)
}

async fn update_room(State(app): State<Arc<App>>, Key(room): Key<RoomId>, body: Bytes) -> Result<StatusCode, ApiError> {
    let RoomBody { name, hub } = parse_body(&body)?;
    app.update(|home| home.update_room(room, name, hub))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_room(State(app): State<Arc<App>>, Key(room): Key<RoomId>) -> Result<StatusCode, ApiError> {
    app.update(|home| home.remove_room(room))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum NewDeviceBody {
    Remote { name: Name, appliance: Appliance },
    Aircon { name: Name, model: Model },
}

async fn add_device(State(app): State<Arc<App>>, Key(room): Key<RoomId>, body: Bytes) -> Result<impl IntoResponse, ApiError> {
    let (name, device) = match parse_body(&body)? {
        NewDeviceBody::Remote { name, appliance } => (name, NewDevice::Remote(appliance)),
        NewDeviceBody::Aircon { name, model } => (name, NewDevice::Aircon(model)),
    };
    app.update(|home| home.add_device(room, name, device)).map(created)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceBody {
    name: Name,
    room: RoomId,
    favorite: bool,
}

async fn update_device(State(app): State<Arc<App>>, Key(device): Key<DeviceId>, body: Bytes) -> Result<StatusCode, ApiError> {
    let DeviceBody { name, room, favorite } = parse_body(&body)?;
    app.update(|home| home.update_device(device, name, room, favorite))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_device(State(app): State<Arc<App>>, Key(device): Key<DeviceId>) -> Result<StatusCode, ApiError> {
    app.update(|home| home.remove_device(device))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn send_setting(State(app): State<Arc<App>>, Key(id): Key<DeviceId>, body: Bytes) -> Result<StatusCode, ApiError> {
    let setting: Setting = parse_body(&body)?;
    let (hub, model) = {
        let store = app.store();
        let (room, device) = store.home().device(id)?;
        let DeviceKind::Aircon(aircon) = device.kind() else { return Err(HomeError::NotAircon.into()) };
        (room.hub(), aircon.model())
    };
    let signal = model.signal(&setting, (app.clock)()).ok_or_else(|| ApiError::invalid("この機種で送れない設定"))?;
    app.send(hub, signal, |home| home.record_sent(id, unix_ms(), setting)).await
}

/// 登録する信号
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum NewSignal {
    /// /received の番号
    Received(u64),
    DurationsUs(SendableSignal),
}

impl NewSignal {
    fn find(self, hubs: &Hubs) -> Result<SendableSignal, ApiError> {
        match self {
            NewSignal::Received(id) => hubs.received(id).ok_or_else(|| ApiError::not_found(format!("受けた信号 {id} は残っていない"))),
            NewSignal::DurationsUs(signal) => Ok(signal),
        }
    }
}

async fn button(State(app): State<Arc<App>>, Key((device, button)): Key<(DeviceId, ButtonId)>) -> Result<Json<Value>, ApiError> {
    let store = app.store();
    let (_, button) = store.home().button(device, button)?;
    Ok(Json(json!({ "label": button.label(), "durations_us": button.signal() })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewButtonBody {
    label: Label,
    signal: NewSignal,
}

async fn add_button(State(app): State<Arc<App>>, Key(device): Key<DeviceId>, body: Bytes) -> Result<impl IntoResponse, ApiError> {
    let NewButtonBody { label, signal } = parse_body(&body)?;
    let signal = signal.find(&app.hubs)?;
    app.update(|home| home.add_button(device, label, signal)).map(created)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ButtonBody {
    label: Label,
    /// 省くと、信号は変えない
    signal: Option<NewSignal>,
}

async fn update_button(State(app): State<Arc<App>>, Key((device, button)): Key<(DeviceId, ButtonId)>, body: Bytes) -> Result<StatusCode, ApiError> {
    let ButtonBody { label, signal } = parse_body(&body)?;
    let signal = signal.map(|signal| signal.find(&app.hubs)).transpose()?;
    app.update(|home| home.update_button(device, button, label, signal))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_button(State(app): State<Arc<App>>, Key((device, button)): Key<(DeviceId, ButtonId)>) -> Result<StatusCode, ApiError> {
    app.update(|home| home.remove_button(device, button))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn press(State(app): State<Arc<App>>, Key((device, id)): Key<(DeviceId, ButtonId)>) -> Result<StatusCode, ApiError> {
    let (hub, signal) = {
        let store = app.store();
        let (room, button) = store.home().button(device, id)?;
        (room.hub(), button.signal().clone())
    };
    app.send(hub, signal, |home| home.record_pressed(device, id, unix_ms())).await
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DurationsBody {
    durations_us: SendableSignal,
}

/// 登録せずに、信号を確かめるため
async fn send_durations(State(app): State<Arc<App>>, Key(hub): Key<HubId>, body: Bytes) -> Result<StatusCode, ApiError> {
    let DurationsBody { durations_us } = parse_body(&body)?;
    app.hubs.send(hub, durations_us).await?;
    Ok(StatusCode::NO_CONTENT)
}
