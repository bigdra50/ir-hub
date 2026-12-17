//! 性質 D1〜D7 と、ファイルへの保存
mod common;

use std::collections::{BTreeSet, HashSet};

use common::*;
use ir_hub_server::*;

const AIRCON: NewDevice = NewDevice::Aircon(Model::FujitsuArRld1j);
const LIGHT: NewDevice = NewDevice::Remote(Appliance::Light);
const ON: Label = Label::Function(Function::On);

/// 部屋か機器かボタン。parent は、入っている部屋か機器
#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: u64,
    parent: Option<u64>,
    label: Label,
    content: String,
}

/// 並び順に。親は、中にあるものより先に並ぶ
fn rows(home: &Home) -> Vec<Row> {
    let mut rows = Vec::new();
    for room in home.rooms() {
        rows.push(Row { id: room.id().0, parent: None, label: Label::Name(room.name().clone()), content: format!("{:?}", room.hub()) });
        for device in room.devices() {
            let content = match device.kind() {
                DeviceKind::Remote(remote) => format!("{} {:?} {:?}", device.favorite(), remote.appliance(), remote.last()),
                DeviceKind::Aircon(aircon) => format!("{} {aircon:?}", device.favorite()),
            };
            rows.push(Row { id: device.id().0, parent: Some(room.id().0), label: Label::Name(device.name().clone()), content });
            for button in device.buttons() {
                rows.push(Row { id: button.id().0, parent: Some(device.id().0), label: button.label().clone(), content: format!("{:?}", button.signal()) });
            }
        }
    }
    rows
}

/// id と、その中にあるものを除いた行
fn without(home: &Home, id: u64) -> Vec<Row> {
    let mut inside = BTreeSet::from([id]);
    let mut outside = Vec::new();
    for row in rows(home) {
        if inside.contains(&row.id) || row.parent.is_some_and(|parent| inside.contains(&parent)) {
            inside.insert(row.id);
        } else {
            outside.push(row);
        }
    }
    outside
}

/// D1〜D3、D7
fn assert_invariants(home: &Home) {
    let rows = rows(home);
    for (i, row) in rows.iter().enumerate() {
        assert!(!rows[..i].iter().any(|other| other.id == row.id), "D1: {home:?}");
        assert!(!rows[..i].iter().any(|other| other.parent == row.parent && other.label == row.label), "D2: {home:?}");
    }
    let hubs: Vec<HubId> = home.rooms().iter().filter_map(Room::hub).collect();
    assert!(hubs.iter().enumerate().all(|(i, hub)| !hubs[..i].contains(hub)), "D3: {home:?}");
    for device in home.rooms().iter().flat_map(Room::devices) {
        let DeviceKind::Remote(remote) = device.kind() else { continue };
        for button in remote.buttons() {
            assert!(!matches!(button.label(), Label::Function(function) if !remote.appliance().functions().contains(function)), "D7: {home:?}");
        }
        assert!(remote.last().is_none_or(|last| remote.buttons().iter().any(|button| button.id() == last.button)), "D7: {home:?}");
    }
}

/// Home を変える操作
#[derive(Clone, Debug)]
enum Op {
    AddRoom(Name, Option<HubId>),
    UpdateRoom(u64, Name, Option<HubId>),
    RemoveRoom(u64),
    AddDevice(u64, Name, NewDevice),
    UpdateDevice(u64, Name, u64, bool),
    RemoveDevice(u64),
    Sent(u64, Setting),
    Pressed(u64, u64),
    AddButton(u64, Label),
    UpdateButton(u64, u64, Label, Option<SendableSignal>),
    RemoveButton(u64, u64),
}

impl Op {
    /// 変えたか、加えたか、消したものの番号。ボタンを消すと、機器の last も変わる
    fn apply(&self, home: &mut Home) -> Result<u64, HomeError> {
        match self.clone() {
            Op::AddRoom(name, hub) => home.add_room(name, hub).map(|id| id.0),
            Op::UpdateRoom(id, name, hub) => home.update_room(RoomId(id), name, hub).map(|()| id),
            Op::RemoveRoom(id) => home.remove_room(RoomId(id)).map(|()| id),
            Op::AddDevice(room, name, device) => home.add_device(RoomId(room), name, device).map(|id| id.0),
            Op::UpdateDevice(id, name, room, favorite) => home.update_device(DeviceId(id), name, RoomId(room), favorite).map(|()| id),
            Op::RemoveDevice(id) => home.remove_device(DeviceId(id)).map(|()| id),
            Op::Sent(id, setting) => home.record_sent(DeviceId(id), 1, setting).map(|()| id),
            Op::Pressed(device, button) => home.record_pressed(DeviceId(device), ButtonId(button), 1).map(|()| device),
            Op::AddButton(device, label) => home.add_button(DeviceId(device), label, signal(&[400])).map(|id| id.0),
            Op::UpdateButton(device, id, label, signal) => home.update_button(DeviceId(device), ButtonId(id), label, signal).map(|()| id),
            Op::RemoveButton(device, id) => home.remove_button(DeviceId(device), ButtonId(id)).map(|()| device),
        }
    }
}

/// 番号が ids の中にある操作のすべて。名前とハブは 2 つずつ、ボタンは、照明にある働き、無い働き、名前
fn all_ops(ids: &[u64]) -> Vec<Op> {
    let names = || ["照明", "TV"].map(name);
    let hubs = [None, Some(ID), Some(HubId([2, 0, 0, 0, 0, 2]))];
    let labels = || [ON, Label::Function(Function::Mute), Label::Name(name("照明"))];
    let heat = Setting::On(Model::FujitsuArRld1j.modes()[0].initial());
    let rooms = || names().into_iter().flat_map(|name| hubs.map(|hub| (name.clone(), hub)));

    let mut ops: Vec<Op> = rooms().map(|(name, hub)| Op::AddRoom(name, hub)).collect();
    for &id in ids {
        ops.extend(rooms().map(|(name, hub)| Op::UpdateRoom(id, name, hub)));
        ops.extend(names().into_iter().flat_map(|name| [LIGHT, AIRCON].map(|device| Op::AddDevice(id, name.clone(), device))));
        ops.extend(labels().map(|label| Op::AddButton(id, label)));
        ops.extend([Op::RemoveRoom(id), Op::RemoveDevice(id), Op::Sent(id, heat), Op::Sent(id, Setting::Off {})]);
        for &other in ids {
            ops.extend(names().into_iter().flat_map(|name| [false, true].map(|favorite| Op::UpdateDevice(id, name.clone(), other, favorite))));
            ops.extend(labels().into_iter().flat_map(|label| [None, Some(signal(&[500]))].map(|signal| Op::UpdateButton(id, other, label.clone(), signal))));
            ops.extend([Op::RemoveButton(id, other), Op::Pressed(id, other)]);
        }
    }
    ops
}

fn next_id(home: &Home) -> u64 {
    serde_json::from_str::<serde_json::Value>(&home.to_json()).unwrap()["next_id"].as_u64().unwrap()
}

/// start から depth 回までの操作でたどり着くすべての状態を調べ、その数を返す
fn check_all(start: Home, depth: usize) -> usize {
    let mut seen = HashSet::from([start.to_json()]);
    let mut states = vec![start];
    for _ in 0..depth {
        let mut next = Vec::new();
        for before in &states {
            let next_id = next_id(before);
            let before_rows = rows(before);
            // 無い番号も 1 つ含める
            let ids: Vec<u64> = before_rows.iter().map(|row| row.id).chain([next_id]).collect();
            for op in all_ops(&ids) {
                let mut after = before.clone();
                let Ok(changed) = op.apply(&mut after) else {
                    assert_eq!(&after, before, "D5: {op:?}");
                    continue;
                };
                let new = !before_rows.iter().any(|row| row.id == changed);
                assert!(!new || changed == next_id, "D1: {before:?} {op:?}");
                assert_eq!(without(&after, changed), without(before, changed), "D4: {before:?} {op:?}");
                let json = after.to_json();
                if seen.contains(&json) {
                    continue;
                }
                assert_invariants(&after);
                assert_eq!(Home::from_json(&json).as_ref().ok(), Some(&after), "D6: {before:?} {op:?}");
                seen.insert(json);
                next.push(after);
            }
        }
        states = next;
    }
    seen.len()
}

#[test]
fn d1_to_d7_from_an_empty_home() {
    let count = check_all(Home::default(), 5);
    // 操作がどれも断られて、何も調べていないことが無いように
    assert!(count > 1000, "{count}");
}

#[test]
fn d1_to_d7_from_a_home_with_devices() {
    let mut home = Home::default();
    let bedroom = home.add_room(name("照明"), Some(ID)).unwrap();
    home.add_room(name("TV"), None).unwrap();
    let light = home.add_device(bedroom, name("照明"), LIGHT).unwrap();
    home.add_device(bedroom, name("TV"), AIRCON).unwrap();
    let on = home.add_button(light, ON, signal(&[400])).unwrap();
    home.add_button(light, Label::Name(name("照明")), signal(&[400])).unwrap();
    home.record_pressed(light, on, 1).unwrap();
    let count = check_all(home, 3);
    assert!(count > 1000, "{count}");
}

#[test]
fn rooms() {
    let mut sut = Home::default();
    let bedroom = sut.add_room(name("寝室"), Some(ID)).unwrap();
    let living = sut.add_room(name("居間"), None).unwrap();
    assert_eq!(sut.add_room(name("寝室"), None), Err(HomeError::NameTaken(name("寝室"))));
    assert_eq!(sut.update_room(living, name("居間"), Some(ID)), Err(HomeError::HubTaken(ID)));
    sut.update_room(bedroom, name("書斎"), None).unwrap();
    sut.update_room(living, name("寝室"), Some(ID)).unwrap();
    let rooms: Vec<_> = sut.rooms().iter().map(|r| (r.id(), r.name().as_str(), r.hub())).collect();
    assert_eq!(rooms, [(bedroom, "書斎", None), (living, "寝室", Some(ID))]);

    let light = sut.add_device(living, name("照明"), LIGHT).unwrap();
    assert_eq!(sut.remove_room(living), Err(HomeError::NotEmpty));
    sut.remove_device(light).unwrap();
    sut.remove_room(living).unwrap();
    assert_eq!(sut.remove_room(living), Err(HomeError::RoomNotFound(living)));
}

#[test]
fn devices() {
    let mut sut = Home::default();
    let bedroom = sut.add_room(name("寝室"), Some(ID)).unwrap();
    let living = sut.add_room(name("居間"), None).unwrap();
    let light = sut.add_device(bedroom, name("照明"), LIGHT).unwrap();
    let aircon = sut.add_device(bedroom, name("エアコン"), AIRCON).unwrap();
    assert_eq!(sut.update_device(light, name("エアコン"), bedroom, false), Err(HomeError::NameTaken(name("エアコン"))));
    let state = |home: &Home| home.device(light).map(|(room, d)| (room.id(), d.name().clone(), d.favorite())).unwrap();
    assert_eq!(state(&sut), (bedroom, name("照明"), false));
    sut.update_device(light, name("天井"), living, true).unwrap();
    assert_eq!(state(&sut), (living, name("天井"), true));

    assert_eq!(sut.record_sent(light, 1, Setting::Off {}), Err(HomeError::NotAircon));
    sut.record_sent(aircon, 5, Setting::Off {}).unwrap();
    let DeviceKind::Aircon(state) = sut.device(aircon).unwrap().1.kind() else { panic!("エアコンとして加えた") };
    assert_eq!(state.last(), Some(Sent { at: 5, setting: Setting::Off {} }));
}

#[test]
fn buttons() {
    let mut sut = Home::default();
    let bedroom = sut.add_room(name("寝室"), Some(ID)).unwrap();
    let light = sut.add_device(bedroom, name("照明"), LIGHT).unwrap();
    let aircon = sut.add_device(bedroom, name("エアコン"), AIRCON).unwrap();
    let theater = Label::Name(name("シアター"));
    let on = sut.add_button(light, ON, signal(&[400])).unwrap();
    let other = sut.add_button(light, theater.clone(), signal(&[600])).unwrap();
    assert_eq!(sut.add_button(light, ON, signal(&[500])), Err(HomeError::LabelTaken(ON)));
    assert_eq!(sut.update_button(light, on, theater.clone(), None), Err(HomeError::LabelTaken(theater)));
    let mute = Label::Function(Function::Mute);
    assert_eq!(sut.add_button(light, mute.clone(), signal(&[500])), Err(HomeError::Unsupported(Appliance::Light, Function::Mute)));
    assert_eq!(sut.update_button(light, on, mute, None), Err(HomeError::Unsupported(Appliance::Light, Function::Mute)));
    assert_eq!(sut.add_button(aircon, ON, signal(&[400])), Err(HomeError::NotRemote));

    let full = Label::Function(Function::Full);
    let state = |home: &Home| home.button(light, on).map(|(room, b)| (room.id(), b.label().clone(), b.signal().clone()));
    sut.update_button(light, on, full.clone(), None).unwrap();
    assert_eq!(state(&sut), Ok((bedroom, full.clone(), signal(&[400]))));
    sut.update_button(light, on, full.clone(), Some(signal(&[500]))).unwrap();
    assert_eq!(state(&sut), Ok((bedroom, full, signal(&[500]))));

    let last = |home: &Home| match home.device(light).unwrap().1.kind() {
        DeviceKind::Remote(remote) => remote.last(),
        DeviceKind::Aircon(_) => panic!("リモコンとして加えた"),
    };
    sut.record_pressed(light, on, 7).unwrap();
    sut.remove_button(light, other).unwrap();
    assert_eq!(last(&sut), Some(Pressed { at: 7, button: on }));
    sut.remove_button(light, on).unwrap();
    assert_eq!(last(&sut), None);
    assert_eq!(sut.remove_button(light, on), Err(HomeError::ButtonNotFound(on)));
    assert_eq!(sut.record_pressed(light, on, 8), Err(HomeError::ButtonNotFound(on)));
}

#[test]
fn functions_do_not_repeat() {
    for appliance in Appliance::ALL {
        let functions = appliance.functions();
        assert!(!functions.is_empty());
        assert!(functions.iter().enumerate().all(|(i, f)| !functions[..i].contains(f)), "{appliance}");
    }
}

#[test]
fn d6_rejects_invalid_json() {
    let room = |id: u64, name: &str, hub: &str, devices: &str| format!(r#"{{"id":{id},"name":"{name}","hub":{hub},"devices":[{devices}]}}"#);
    let remote = |id: u64, name: &str, buttons: &str, last: &str| {
        format!(r#"{{"id":{id},"name":"{name}","favorite":false,"kind":{{"type":"remote","appliance":"tv","buttons":[{buttons}],"last":{last}}}}}"#)
    };
    let button = |id: u64, label: &str| format!(r#"{{"id":{id},"label":{label},"durations_us":[400]}}"#);
    let file = |next_id: u64, rooms: &str| format!(r#"{{"version":1,"next_id":{next_id},"rooms":[{rooms}]}}"#);
    let hub = format!(r#""{ID}""#);
    let power = button(3, r#"{"function":"power"}"#);
    let valid = file(4, &room(1, "a", &hub, &remote(2, "tv", &power, r#"{"at":1,"button":3}"#)));
    assert!(Home::from_json(&valid).is_ok(), "{valid}");
    for invalid in [
        "".into(),
        "{}".into(),
        valid.replace(r#""version":1"#, r#""version":2"#),
        valid.replace(r#""next_id":4"#, r#""next_id":3"#),
        valid.replace(r#""id":3"#, r#""id":1"#),
        valid.replace("[400]", "[400,400]"),
        valid.replace(r#""name":"tv""#, r#""name":"""#),
        valid.replace(r#""button":3"#, r#""button":2"#),
        valid.replace(r#""function":"power""#, r#""function":"night""#),
        valid.replace(r#""function":"power""#, r#""function":"x""#),
        file(9, &format!("{},{}", room(1, "a", "null", ""), room(2, "a", "null", ""))),
        file(9, &format!("{},{}", room(1, "a", &hub, ""), room(2, "b", &hub, ""))),
        file(9, &room(1, "a", "null", &format!("{},{}", remote(2, "tv", "", "null"), remote(3, "tv", "", "null")))),
        file(9, &room(1, "a", "null", &remote(2, "tv", &format!("{power},{}", button(4, r#"{"function":"power"}"#)), "null"))),
    ] {
        assert!(Home::from_json(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn store_keeps_the_home_in_a_file() {
    let dir = std::env::temp_dir().join(format!("ir-hub-server-store-{}", std::process::id()));
    let path = dir.join("home.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut sut = Store::open(&path).unwrap();
    assert_eq!(sut.home(), &Home::default());
    sut.update(|home| home.add_room(name("寝室"), Some(ID))).unwrap();
    sut.update(|home| home.add_room(name("居間"), None)).unwrap();
    let saved = sut.home().clone();
    assert_eq!(saved.rooms().len(), 2);
    assert_eq!(Store::open(&path).unwrap().home(), &saved);
    assert!(matches!(sut.update(|home| home.add_room(name("寝室"), None)), Err(UpdateError::Rejected(_))));

    // A2
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(matches!(sut.update(|home| home.add_room(name("書斎"), None)), Err(UpdateError::Io(_))));
    assert_eq!(sut.home(), &saved);

    // 壊れたファイルを空として扱うと、次の保存で消してしまう
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, "{").unwrap();
    assert!(Store::open(&path).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
