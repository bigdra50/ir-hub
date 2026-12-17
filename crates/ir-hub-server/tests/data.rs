//! 性質 S1〜S3、E1、E2、L1〜L3 と、名前の規則。S3 の長さの比べ方は src/signal/proofs.rs で証明する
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
fn s3_is_same() {
    let sut = signal(&[3285, 1597, 437, 410, 437]);
    for same in [[3285, 1597, 437, 410, 437], [3613, 1397, 637, 210, 237]] {
        assert!(sut.is_same(&signal(&same)) && signal(&same).is_same(&sut), "{same:?}");
    }
    // 4 番目は、0 のスペースと 1 のスペースの違い
    for different in [&[3285, 1597, 437, 1200, 437][..], &[3651, 1597, 437, 410, 437], &[3285, 1597, 437]] {
        assert!(!sut.is_same(&signal(different)) && !signal(different).is_same(&sut), "{different:?}");
    }
}

#[test]
fn names() {
    for text in ["点灯", "a/b", "点灯 2", &"あ".repeat(MAX_NAME_CHARS)] {
        assert_eq!(text.parse::<Name>().unwrap().as_str(), text);
    }
    for text in ["", " a", "a ", "a\nb", &"あ".repeat(MAX_NAME_CHARS + 1)] {
        assert!(text.parse::<Name>().is_err(), "{text:?}");
    }
}
