//! 性質 S1〜S3、E1、E2、L1〜L3、R1〜R4
mod common;

use common::*;
use ir_hub_core::{Climate, Line, Link, LinkError, SendReader, SensorError, MAX_DURATIONS, MAX_SEND_US};
use ir_hub_server::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn s1_accepts_only_sendable(durations_us in prop::collection::vec(0u16..=u16::MAX, 0..8)) {
        let sendable = durations_us.len() % 2 == 1 && durations_us.iter().all(|us| (1..=MAX_SEND_US).contains(us));
        prop_assert_eq!(SendableSignal::try_from(durations_us).is_ok(), sendable);
    }

    #[test]
    fn s2_hub_reads_the_send_line(signal in any_signal()) {
        let mut reader = SendReader::<MAX_DURATIONS>::new();
        let read: Vec<_> = signal.send_line().bytes().filter_map(|byte| reader.push(byte).map(|r| r.map(<[u16]>::to_vec))).collect();
        prop_assert_eq!(read, vec![Ok(signal.durations_us().to_vec())]);
    }

    #[test]
    fn s3_small_errors_are_the_same(a in any_signal(), errors in prop::collection::vec(-200i32..=200, 80)) {
        prop_assert!(a.is_same(&a));
        let near: Vec<u16> = a.durations_us().iter().zip(errors).map(|(&us, e)| (i32::from(us) + e).clamp(1, MAX_SEND_US.into()) as u16).collect();
        let near = SendableSignal::try_from(near).unwrap();
        prop_assert!(a.is_same(&near) && near.is_same(&a));
    }

    #[test]
    fn s3_one_different_bit_is_not_the_same(a in any_signal(), at in any::<prop::sample::Index>(), us in 250..=MAX_SEND_US / 2) {
        let mut a = a.durations_us().to_vec();
        let at = at.index(a.len());
        // 1 のスペースは 0 のスペースの 2 倍以上ある
        a[at] = us;
        let mut b = a.clone();
        b[at] *= 2;
        prop_assert!(!signal(&a).is_same(&signal(&b)) && !signal(&b).is_same(&signal(&a)));
    }

    #[test]
    fn e1_reads_signals(signal in any_signal()) {
        prop_assert_eq!(Event::parse(&ir_line(&signal)), Some(Event::Received(signal)));
    }

    #[test]
    fn e1_reads_climate(centi_celsius: i32, centi_percent: u16) {
        let climate = Climate { centi_celsius, centi_percent };
        prop_assert_eq!(Event::parse(&Line::Env(climate).to_string()), Some(Event::Climate(climate)));
    }

    #[test]
    fn e1_reads_the_rest(mac: [u8; 6], count: usize, dbm: i8) {
        let id = HubId(mac);
        prop_assert_eq!(Event::parse(&Line::Hub(mac).to_string()), Some(Event::Hub(id)));
        prop_assert_eq!(id.to_string().parse(), Ok(id));
        prop_assert_eq!(Event::parse(&Line::Sent(count).to_string()), Some(Event::Reply(Reply::Sent(count))));
        prop_assert_eq!(Event::parse(&Line::Rssi { dbm }.to_string()), Some(Event::Rssi(dbm)));
    }

    #[test]
    fn e2_never_panics(text in any::<String>(), head in prop::sample::select(vec!["", "ir ", "env ", "hub ", "sent ", "rssi ", "env-error "])) {
        let _ = Event::parse(&format!("{head}{text}"));
    }

    #[test]
    fn l1_l2_l3_received_log(pushes in prop::collection::vec((0u64..1000, 0usize..20), 0..120), after in 0u64..1200) {
        let mut sut = ReceivedLog::default();
        let mut expected = Vec::new();
        for (now_ms, half) in pushes {
            let signal = signal(&vec![400; 2 * half + 1]);
            let id = sut.push(now_ms, ID, signal.clone());
            prop_assert_eq!(id.is_some(), 2 * half + 1 >= MIN_DURATIONS);
            if let Some(id) = id {
                prop_assert!(id >= now_ms);
                prop_assert!(expected.last().is_none_or(|(last, _)| id > *last));
                expected.push((id, signal));
            }
        }
        let expected: Vec<_> = expected.iter().skip(expected.len().saturating_sub(CAPACITY)).filter(|(id, _)| *id > after).cloned().collect();
        let actual: Vec<_> = sut.after(after).map(|r| (r.id, r.signal.clone())).collect();
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn r1_names_are_unique(remotes in any_remotes()) {
        let remote_names: Vec<_> = remotes.iter().map(Remote::name).collect();
        prop_assert!(all_different(&remote_names));
        for remote in remotes.iter() {
            let button_names: Vec<_> = remote.buttons().iter().map(Button::name).collect();
            prop_assert!(!button_names.is_empty() && all_different(&button_names));
        }
    }

    #[test]
    fn r2_put(remotes in any_remotes(), remote in any_name(), button in any_name(), signal in any_signal()) {
        let after = remotes.put(&remote, &button, signal.clone());
        prop_assert_eq!(after.get(&remote, &button), Some(&signal));
        prop_assert_eq!(without(&after, &remote, &button), without(&remotes, &remote, &button));
        let position = |remotes: &Remotes| flatten(remotes).iter().position(|(r, b, _)| r == &remote && b == &button);
        match position(&remotes) {
            Some(before) => prop_assert_eq!(position(&after), Some(before)),
            None => prop_assert_eq!(after.iter().find(|r| r.name() == &remote).unwrap().buttons().last().unwrap().name(), &button),
        }
        if !remotes.iter().any(|r| r.name() == &remote) {
            prop_assert_eq!(after.iter().last().unwrap().name(), &remote);
        }
    }

    #[test]
    fn r3_remove(remotes in any_remotes(), remote in any_name(), button in any_name()) {
        match remotes.remove(&remote, &button) {
            None => prop_assert_eq!(remotes.get(&remote, &button), None),
            Some(after) => {
                prop_assert!(remotes.get(&remote, &button).is_some());
                prop_assert_eq!(flatten(&after), without(&remotes, &remote, &button));
                prop_assert!(after.iter().all(|remote| !remote.buttons().is_empty()));
            }
        }
    }

    #[test]
    fn r4_json(remotes in any_remotes()) {
        prop_assert_eq!(Remotes::from_json(&remotes.to_json()).unwrap(), remotes);
    }
}

fn all_different(names: &[&Name]) -> bool {
    names.iter().enumerate().all(|(i, name)| !names[..i].contains(name))
}

fn without(remotes: &Remotes, remote: &Name, button: &Name) -> Vec<(Name, Name, SendableSignal)> {
    flatten(remotes).into_iter().filter(|(r, b, _)| !(r == remote && b == button)).collect()
}

#[test]
fn e1_errors_and_lines_without_an_event() {
    for line in [Line::IrOverflow, Line::IrLost(3), Line::Link(Link::Server), Line::LinkError(LinkError::Dhcp)] {
        assert_eq!(Event::parse(&line.to_string()), None);
    }
    for error in [SensorError::Bus, SensorError::Crc] {
        assert_eq!(Event::parse(&Line::EnvError(error).to_string()), Some(Event::ClimateError));
    }
    assert_eq!(Event::parse(&Line::SendError.to_string()), Some(Event::Reply(Reply::Interrupted)));
    assert_eq!(Event::parse(&Line::InvalidSend.to_string()), Some(Event::Reply(Reply::Rejected)));
    // 送れない信号は、登録しても使えない
    assert_eq!(Event::parse(&Line::Ir(&[u32::from(MAX_SEND_US) + 1]).to_string()), None);
}

#[test]
fn s1_number_of_durations() {
    assert!(SendableSignal::try_from(vec![1; MAX_DURATIONS]).is_ok());
    assert!(SendableSignal::try_from(vec![1; MAX_DURATIONS + 2]).is_err());
}

#[test]
fn names() {
    for text in ["点灯", "a/b", "点灯 2", &"あ".repeat(MAX_NAME_CHARS)] {
        assert_eq!(text.parse::<Name>().unwrap().as_str(), text);
    }
    for text in ["", " a", "a ", "a\nb", ".", "..", &"あ".repeat(MAX_NAME_CHARS + 1)] {
        assert!(text.parse::<Name>().is_err(), "{text:?}");
    }
}

#[test]
fn r4_rejects_invalid_json() {
    let button = |name: &str, us: &str| format!(r#"{{"name":"{name}","durations_us":[{us}]}}"#);
    let remote = |name: &str, buttons: &str| format!(r#"{{"name":"{name}","buttons":[{buttons}]}}"#);
    let file = |remotes: &str| format!(r#"{{"remotes":[{remotes}]}}"#);
    let on = button("on", "400");
    assert!(Remotes::from_json(&file(&remote("tv", &on))).is_ok());
    for invalid in [
        "",
        "{}",
        &file(&remote("tv", "")),
        &file(&remote("tv", &format!("{on},{on}"))),
        &file(&format!("{0},{0}", remote("tv", &on))),
        &file(&remote("", &on)),
        &file(&remote("tv", &button("on", "400,400"))),
        &file(&remote("tv", &button("on", "0"))),
        &file(&remote("tv", &button("on", "65535"))),
    ] {
        assert!(Remotes::from_json(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn store_keeps_the_remotes_in_a_file() {
    let dir = std::env::temp_dir().join(format!("ir-hub-server-store-{}", std::process::id()));
    let path = dir.join("remotes.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut sut = Store::open(&path).unwrap();
    assert_eq!(sut.remotes(), &Remotes::default());
    let remotes = Remotes::default().put(&name("照明"), &name("点灯"), signal(&[400, 1200, 400]));
    sut.save(Remotes::default()).unwrap();
    sut.save(remotes.clone()).unwrap();
    assert_eq!(Store::open(&path).unwrap().remotes(), &remotes);

    // A2
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(sut.save(Remotes::default()).is_err());
    assert_eq!(sut.remotes(), &remotes);

    // 壊れたファイルを空の登録として扱うと、次の保存で消してしまう
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, "{").unwrap();
    assert!(Store::open(&path).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
