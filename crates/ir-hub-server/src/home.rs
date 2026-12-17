use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Aircon, Appliance, Function, HubId, Model, Name, SendableSignal, Setting};

/// ファイルの形の版。形を変えるときは増やし、前の版を読めるようにする
const VERSION: u32 = 1;

macro_rules! id {
    ($name:ident) => {
        /// 部屋、機器、ボタンを通して重ならず、消しても使い回さない番号
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);
    };
}
id!(RoomId);
id!(DeviceId);
id!(ButtonId);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HomeFile", into = "HomeFile")]
pub struct Home {
    next_id: u64,
    rooms: Vec<Room>,
}

/// 赤外線の届く範囲。ハブは 1 台まで
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Room {
    id: RoomId,
    name: Name,
    hub: Option<HubId>,
    devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    id: DeviceId,
    name: Name,
    favorite: bool,
    kind: DeviceKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum DeviceKind {
    /// 受けた信号を、ボタンとして登録したリモコン
    Remote(Remote),
    /// 信号を組み立てられるエアコン
    Aircon(Aircon),
}

/// 赤外線は一方向で、機器の今の状態は分からない。覚えるのは、ハブから最後に送ったボタンだけ
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remote {
    appliance: Appliance,
    buttons: Vec<Button>,
    last: Option<Pressed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pressed {
    /// UNIX 時刻のミリ秒
    pub at: u64,
    pub button: ButtonId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    id: ButtonId,
    label: Label,
    #[serde(rename = "durations_us")]
    signal: SendableSignal,
}

/// ボタンの見分け方
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Label {
    /// 機器の種類で決まる働き
    Function(Function),
    /// 利用者が付けた名前
    Name(Name),
}

/// 加える機器の種類
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewDevice {
    Remote(Appliance),
    Aircon(Model),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeError {
    RoomNotFound(RoomId),
    DeviceNotFound(DeviceId),
    ButtonNotFound(ButtonId),
    /// 部屋どうしか、同じ部屋の機器どうしで、同じ名前がある
    NameTaken(Name),
    /// 同じ機器に、同じ働きか名前のボタンがある
    LabelTaken(Label),
    /// その種類の機器に無い働き
    Unsupported(Appliance, Function),
    /// ほかの部屋に割り当てている
    HubTaken(HubId),
    /// 機器の残っている部屋は消せない
    NotEmpty,
    NotRemote,
    NotAircon,
}

/// D1〜D3 と D7 を確かめる前の Home
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HomeFile {
    version: u32,
    next_id: u64,
    rooms: Vec<Room>,
}

impl Default for Home {
    fn default() -> Home {
        Home { next_id: 1, rooms: Vec::new() }
    }
}

/// 誤りなら、Home は変わらない（D5）
impl Home {
    pub fn rooms(&self) -> &[Room] {
        &self.rooms
    }

    pub fn device(&self, id: DeviceId) -> Result<(&Room, &Device), HomeError> {
        let mut all = self.rooms.iter().flat_map(|room| room.devices.iter().map(move |device| (room, device)));
        all.find(|(_, device)| device.id == id).ok_or(HomeError::DeviceNotFound(id))
    }

    pub fn button(&self, device: DeviceId, id: ButtonId) -> Result<(&Room, &Button), HomeError> {
        let (room, device) = self.device(device)?;
        device.buttons().iter().find(|button| button.id == id).map(|button| (room, button)).ok_or(HomeError::ButtonNotFound(id))
    }

    pub fn add_room(&mut self, name: Name, hub: Option<HubId>) -> Result<RoomId, HomeError> {
        self.check_room(None, &name, hub)?;
        let id = RoomId(self.new_id());
        self.rooms.push(Room { id, name, hub, devices: Vec::new() });
        Ok(id)
    }

    pub fn update_room(&mut self, id: RoomId, name: Name, hub: Option<HubId>) -> Result<(), HomeError> {
        self.room(id)?;
        self.check_room(Some(id), &name, hub)?;
        let room = self.room_mut(id)?;
        room.name = name;
        room.hub = hub;
        Ok(())
    }

    pub fn remove_room(&mut self, id: RoomId) -> Result<(), HomeError> {
        if !self.room(id)?.devices.is_empty() {
            return Err(HomeError::NotEmpty);
        }
        self.rooms.retain(|room| room.id != id);
        Ok(())
    }

    pub fn add_device(&mut self, room: RoomId, name: Name, device: NewDevice) -> Result<DeviceId, HomeError> {
        check_name(&name, self.room(room)?.devices.iter().map(Device::name))?;
        let id = DeviceId(self.new_id());
        let kind = match device {
            NewDevice::Remote(appliance) => DeviceKind::Remote(Remote { appliance, buttons: Vec::new(), last: None }),
            NewDevice::Aircon(model) => DeviceKind::Aircon(Aircon::new(model)),
        };
        self.room_mut(room)?.devices.push(Device { id, name, favorite: false, kind });
        Ok(id)
    }

    /// 部屋を移すと、その部屋の最後に加わる
    pub fn update_device(&mut self, id: DeviceId, name: Name, room: RoomId, favorite: bool) -> Result<(), HomeError> {
        let (from, device) = self.device(id)?;
        let (from, mut device) = (from.id, device.clone());
        check_name(&name, self.room(room)?.devices.iter().filter(|d| d.id != id).map(Device::name))?;
        device.name = name;
        device.favorite = favorite;
        if from == room {
            *self.device_mut(id)? = device;
        } else {
            self.remove_device(id)?;
            self.room_mut(room)?.devices.push(device);
        }
        Ok(())
    }

    pub fn remove_device(&mut self, id: DeviceId) -> Result<(), HomeError> {
        let room = self.device(id)?.0.id;
        self.room_mut(room)?.devices.retain(|device| device.id != id);
        Ok(())
    }

    /// エアコンに設定を送ったことを覚える。setting は、その機種で送れるもの
    pub fn record_sent(&mut self, id: DeviceId, at: u64, setting: Setting) -> Result<(), HomeError> {
        match &mut self.device_mut(id)?.kind {
            DeviceKind::Aircon(aircon) => aircon.record(at, setting),
            DeviceKind::Remote(_) => return Err(HomeError::NotAircon),
        }
        Ok(())
    }

    /// リモコンのボタンを送ったことを覚える
    pub fn record_pressed(&mut self, device: DeviceId, button: ButtonId, at: u64) -> Result<(), HomeError> {
        let remote = self.remote_mut(device)?;
        remote.position(button)?;
        remote.last = Some(Pressed { at, button });
        Ok(())
    }

    pub fn add_button(&mut self, device: DeviceId, label: Label, signal: SendableSignal) -> Result<ButtonId, HomeError> {
        self.remote_mut(device)?.check_label(None, &label)?;
        let id = ButtonId(self.new_id());
        self.remote_mut(device)?.buttons.push(Button { id, label, signal });
        Ok(id)
    }

    /// signal が None なら、信号は変えない
    pub fn update_button(&mut self, device: DeviceId, id: ButtonId, label: Label, signal: Option<SendableSignal>) -> Result<(), HomeError> {
        let remote = self.remote_mut(device)?;
        let at = remote.position(id)?;
        remote.check_label(Some(id), &label)?;
        let button = &mut remote.buttons[at];
        button.label = label;
        if let Some(signal) = signal {
            button.signal = signal;
        }
        Ok(())
    }

    pub fn remove_button(&mut self, device: DeviceId, id: ButtonId) -> Result<(), HomeError> {
        let remote = self.remote_mut(device)?;
        let at = remote.position(id)?;
        remote.buttons.remove(at);
        remote.last = remote.last.filter(|last| last.button != id);
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("文字列と数だけなので、必ず JSON にできる")
    }

    pub fn from_json(text: &str) -> Result<Home, serde_json::Error> {
        serde_json::from_str(text)
    }

    fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// id は、名前とハブを変える部屋
    fn check_room(&self, id: Option<RoomId>, name: &Name, hub: Option<HubId>) -> Result<(), HomeError> {
        let others = || self.rooms.iter().filter(|room| Some(room.id) != id);
        check_name(name, others().map(Room::name))?;
        match hub.filter(|hub| others().any(|room| room.hub == Some(*hub))) {
            Some(hub) => Err(HomeError::HubTaken(hub)),
            None => Ok(()),
        }
    }

    fn room(&self, id: RoomId) -> Result<&Room, HomeError> {
        self.rooms.iter().find(|room| room.id == id).ok_or(HomeError::RoomNotFound(id))
    }

    fn room_mut(&mut self, id: RoomId) -> Result<&mut Room, HomeError> {
        self.rooms.iter_mut().find(|room| room.id == id).ok_or(HomeError::RoomNotFound(id))
    }

    fn device_mut(&mut self, id: DeviceId) -> Result<&mut Device, HomeError> {
        self.rooms.iter_mut().flat_map(|room| &mut room.devices).find(|device| device.id == id).ok_or(HomeError::DeviceNotFound(id))
    }

    fn remote_mut(&mut self, device: DeviceId) -> Result<&mut Remote, HomeError> {
        match &mut self.device_mut(device)?.kind {
            DeviceKind::Remote(remote) => Ok(remote),
            DeviceKind::Aircon(_) => Err(HomeError::NotRemote),
        }
    }
}

impl Remote {
    pub fn appliance(&self) -> Appliance {
        self.appliance
    }

    pub fn buttons(&self) -> &[Button] {
        &self.buttons
    }

    pub fn last(&self) -> Option<Pressed> {
        self.last
    }

    fn position(&self, id: ButtonId) -> Result<usize, HomeError> {
        self.buttons.iter().position(|button| button.id == id).ok_or(HomeError::ButtonNotFound(id))
    }

    /// D7
    fn check(&self) -> Result<(), String> {
        for Button { label, .. } in &self.buttons {
            if let Label::Function(function) = label {
                if !self.appliance.has(*function) {
                    return Err(HomeError::Unsupported(self.appliance, *function).to_string());
                }
            }
        }
        match self.last {
            Some(last) => self.position(last.button).map(|_| ()).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }

    /// id は、働きか名前を変えるボタン
    fn check_label(&self, id: Option<ButtonId>, label: &Label) -> Result<(), HomeError> {
        match label {
            Label::Function(function) if !self.appliance.has(*function) => Err(HomeError::Unsupported(self.appliance, *function)),
            _ if self.buttons.iter().any(|button| Some(button.id) != id && button.label == *label) => Err(HomeError::LabelTaken(label.clone())),
            _ => Ok(()),
        }
    }
}

impl Room {
    pub fn id(&self) -> RoomId {
        self.id
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    pub fn hub(&self) -> Option<HubId> {
        self.hub
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }
}

impl Device {
    pub fn id(&self) -> DeviceId {
        self.id
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    pub fn favorite(&self) -> bool {
        self.favorite
    }

    pub fn kind(&self) -> &DeviceKind {
        &self.kind
    }

    /// エアコンでは空
    pub fn buttons(&self) -> &[Button] {
        match &self.kind {
            DeviceKind::Remote(remote) => remote.buttons(),
            DeviceKind::Aircon(_) => &[],
        }
    }
}

impl Button {
    pub fn id(&self) -> ButtonId {
        self.id
    }

    pub fn label(&self) -> &Label {
        &self.label
    }

    pub fn signal(&self) -> &SendableSignal {
        &self.signal
    }
}

impl From<Home> for HomeFile {
    fn from(Home { next_id, rooms }: Home) -> HomeFile {
        HomeFile { version: VERSION, next_id, rooms }
    }
}

impl TryFrom<HomeFile> for Home {
    type Error = String;

    fn try_from(HomeFile { version, next_id, rooms }: HomeFile) -> Result<Home, String> {
        if version != VERSION {
            return Err(format!("version {version} は読めない（読めるのは {VERSION}）"));
        }
        let devices = || rooms.iter().flat_map(Room::devices);
        let mut ids: Vec<u64> = rooms.iter().map(|room| room.id.0).collect();
        ids.extend(devices().map(|device| device.id.0));
        ids.extend(devices().flat_map(Device::buttons).map(|button| button.id.0));
        if let Some(id) = ids.iter().find(|&&id| id >= next_id) {
            return Err(format!("番号 {id} が next_id 以上"));
        }
        all_different(ids)?;
        all_different(rooms.iter().map(Room::name))?;
        all_different(rooms.iter().filter_map(Room::hub))?;
        for room in &rooms {
            all_different(room.devices.iter().map(Device::name))?;
        }
        for device in devices() {
            all_different(device.buttons().iter().map(Button::label))?;
            if let DeviceKind::Remote(remote) = &device.kind {
                remote.check()?;
            }
        }
        Ok(Home { next_id, rooms })
    }
}

fn all_different<T: PartialEq + fmt::Display>(items: impl IntoIterator<Item = T>) -> Result<(), String> {
    let items: Vec<T> = items.into_iter().collect();
    match items.iter().enumerate().find(|(i, item)| items[..*i].contains(item)) {
        Some((_, item)) => Err(format!("{item} が 2 つある")),
        None => Ok(()),
    }
}

fn check_name<'a>(name: &Name, mut others: impl Iterator<Item = &'a Name>) -> Result<(), HomeError> {
    if others.any(|other| other == name) {
        Err(HomeError::NameTaken(name.clone()))
    } else {
        Ok(())
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Label::Function(function) => function.fmt(f),
            Label::Name(name) => name.fmt(f),
        }
    }
}

impl fmt::Display for HomeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HomeError::RoomNotFound(id) => write!(f, "部屋 {} は無い", id.0),
            HomeError::DeviceNotFound(id) => write!(f, "機器 {} は無い", id.0),
            HomeError::ButtonNotFound(id) => write!(f, "ボタン {} は無い", id.0),
            HomeError::NameTaken(name) => write!(f, "「{name}」は使われている"),
            HomeError::LabelTaken(label) => write!(f, "「{label}」のボタンは登録してある"),
            HomeError::Unsupported(appliance, function) => write!(f, "{appliance} の機器に、{function} のボタンは無い"),
            HomeError::HubTaken(hub) => write!(f, "ハブ {hub} はほかの部屋に割り当てている"),
            HomeError::NotEmpty => write!(f, "機器が残っている部屋は消せない"),
            HomeError::NotRemote => write!(f, "リモコンではない機器には、ボタンが無い"),
            HomeError::NotAircon => write!(f, "エアコンではない"),
        }
    }
}
