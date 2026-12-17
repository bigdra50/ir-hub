//! 行の形と、性質 O1、O2
use ir_hub_core::*;
use proptest::prelude::*;

fn any_line() -> impl Strategy<Value = Line<'static>> {
    prop_oneof![
        prop::collection::vec(any::<u32>(), 1..64).prop_map(|us| Line::Ir(us.leak())),
        Just(Line::IrOverflow),
        any::<u32>().prop_map(Line::IrLost),
        (any::<i32>(), any::<u16>()).prop_map(|(centi_celsius, centi_percent)| Line::Env(Climate { centi_celsius, centi_percent })),
        prop::sample::select(vec![SensorError::Bus, SensorError::Crc]).prop_map(Line::EnvError),
        any::<usize>().prop_map(Line::Sent),
        Just(Line::SendError),
        Just(Line::InvalidSend),
        any::<[u8; 6]>().prop_map(Line::Hub),
        prop::sample::select(vec![Link::Down, Link::Wifi, Link::Server]).prop_map(Line::Link),
        prop::sample::select(vec![LinkError::AccessPointNotFound, LinkError::Auth, LinkError::Wifi, LinkError::Dhcp, LinkError::ServerNotFound, LinkError::Server])
            .prop_map(Line::LinkError),
        any::<i8>().prop_map(|dbm| Line::Rssi { dbm }),
    ]
}

proptest! {
    #[test]
    fn o1_one_ascii_line(line in any_line()) {
        let text = line.to_string();
        prop_assert!(!text.is_empty() && text.bytes().all(|byte| (b' '..=b'~').contains(&byte)), "{text:?}");
    }

    #[test]
    fn o2_len(line in any_line()) {
        prop_assert_eq!(line.len(), line.to_string().len());
    }
}

#[test]
fn examples() {
    let examples = [
        (Line::Ir(&[3400, 1700, 425]), "ir 3400 1700 425"),
        (Line::IrOverflow, "ir-overflow"),
        (Line::IrLost(3), "ir-lost 3"),
        (Line::Env(Climate { centi_celsius: 2345, centi_percent: 4807 }), "env 23.45 48.07"),
        (Line::Env(Climate { centi_celsius: 5, centi_percent: 10000 }), "env 0.05 100.00"),
        (Line::Env(Climate { centi_celsius: -5, centi_percent: 0 }), "env -0.05 0.00"),
        (Line::Env(Climate { centi_celsius: -1230, centi_percent: 900 }), "env -12.30 9.00"),
        (Line::EnvError(SensorError::Bus), "env-error bus"),
        (Line::EnvError(SensorError::Crc), "env-error crc"),
        (Line::Sent(531), "sent 531"),
        (Line::SendError, "send-error"),
        (Line::InvalidSend, "invalid-send"),
        (Line::Hub([0x02, 0, 0, 0xAB, 0xCD, 0xEF]), "hub 020000abcdef"),
        (Line::Link(Link::Down), "link down"),
        (Line::Link(Link::Wifi), "link wifi"),
        (Line::Link(Link::Server), "link server"),
        (Line::LinkError(LinkError::AccessPointNotFound), "link-error ap-not-found"),
        (Line::LinkError(LinkError::Auth), "link-error auth"),
        (Line::LinkError(LinkError::Wifi), "link-error wifi"),
        (Line::LinkError(LinkError::Dhcp), "link-error dhcp"),
        (Line::LinkError(LinkError::ServerNotFound), "link-error server-not-found"),
        (Line::LinkError(LinkError::Server), "link-error server"),
        (Line::Rssi { dbm: -52 }, "rssi -52"),
    ];
    for (line, text) in examples {
        assert_eq!(line.to_string(), text);
    }
}

#[test]
fn from_recordings() {
    assert_eq!(Line::from(Recording::Complete(&[425])), Line::Ir(&[425]));
    assert_eq!(Line::from(Recording::Overflow), Line::IrOverflow);
}
