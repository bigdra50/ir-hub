//! 設定のファイルの性質 W1、W2
use ir_hub_core::*;
use proptest::prelude::*;

type Fields<'a> = (&'a str, &'a str, Server<'a>);

/// パスワードをうっかり表示しないよう、NetworkConfig は Debug を持たない
fn parse(text: &str) -> Result<Fields<'_>, InvalidConfig> {
    NetworkConfig::parse(text).map(|config| (config.ssid, config.password, config.server))
}

proptest! {
    #[test]
    fn w1_values_are_kept(
        ssid in "([ -~]{1,32}|[ぁ-ん]{1,10})",
        password in "[ -~]{8,63}",
        host in "[A-Za-z0-9.-]{1,253}",
        port in 1..=u16::MAX,
        order in Just([0, 1, 2]).prop_shuffle(),
        eol in prop::sample::select(vec!["\n", "\r\n"]),
    ) {
        let lines = [format!("WIFI_SSID={ssid}"), format!("WIFI_PASSWORD={password}"), format!("SERVER={host}:{port}")];
        let text = order.map(|i| lines[i].as_str()).join(&format!("{eol}# 説明{eol}{eol}"));
        prop_assert_eq!(parse(&text), Ok((ssid.as_str(), password.as_str(), Server { host: &host, port })));
    }

    #[test]
    fn w2_ok_is_in_range(text in "((WIFI_SSID|WIFI_PASSWORD|SERVER)=(\\PC{0,40}|[a-z]{8,20}|[a-z0-9.]{1,9}:[0-9]{1,6})\n){0,4}") {
        if let Ok((ssid, password, server)) = parse(&text) {
            prop_assert!((1..=32).contains(&ssid.len()) && (8..=63).contains(&password.len()) && !server.host.is_empty() && server.port != 0);
        }
    }
}

const SSID: &str = "WIFI_SSID=home\n";
const PASSWORD: &str = "WIFI_PASSWORD=p=ss #1 \n";
const SERVER: &str = "SERVER=server.local:8792\n";

#[track_caller]
fn assert_err(lines: &[&str], error: InvalidConfig) {
    assert_eq!(parse(&lines.concat()), Err(error), "{lines:?}");
}

#[test]
fn example() {
    let text = [SSID, PASSWORD, SERVER].concat();
    assert_eq!(parse(&text), Ok(("home", "p=ss #1 ", Server { host: "server.local", port: 8792 })));
    let text = [SSID, PASSWORD, "SERVER=192.0.2.10:1"].concat();
    assert_eq!(parse(&text), Ok(("home", "p=ss #1 ", Server { host: "192.0.2.10", port: 1 })));
}

#[test]
fn w2_lines() {
    assert_err(&[PASSWORD, SERVER], InvalidConfig::Missing(Key::WifiSsid));
    assert_err(&[SSID, SERVER], InvalidConfig::Missing(Key::WifiPassword));
    assert_err(&[SSID, PASSWORD], InvalidConfig::Missing(Key::Server));
    assert_err(&[SSID, PASSWORD, SERVER, SSID], InvalidConfig::Repeated(Key::WifiSsid));
    assert_err(&[SSID, PASSWORD, SERVER, "PORT=1\n"], InvalidConfig::UnknownLine { number: 4 });
    assert_err(&[SSID, PASSWORD, "\n", "SERVER\n"], InvalidConfig::UnknownLine { number: 4 });
}

#[test]
fn w2_values() {
    for ssid in ["", &"a".repeat(33), &"あ".repeat(11)] {
        assert_err(&[&format!("WIFI_SSID={ssid}\n"), PASSWORD, SERVER], InvalidConfig::OutOfRange(Key::WifiSsid));
    }
    for password in ["", "1234567", &"a".repeat(64), "パスワード"] {
        assert_err(&[SSID, &format!("WIFI_PASSWORD={password}\n"), SERVER], InvalidConfig::OutOfRange(Key::WifiPassword));
    }
    let long = "a".repeat(254) + ":1";
    for server in ["", "server.local", ":1", "server.local:", "server.local:0", "server.local:+1", "server.local:65536", "[::1]:1", " a:1", &long] {
        assert_err(&[SSID, PASSWORD, &format!("SERVER={server}\n")], InvalidConfig::OutOfRange(Key::Server));
    }
}

/// build.rs がそのまま表示する
#[test]
fn error_messages() {
    let messages = [
        (InvalidConfig::Missing(Key::WifiSsid), "WIFI_SSID is missing"),
        (InvalidConfig::Repeated(Key::Server), "SERVER is repeated"),
        (InvalidConfig::UnknownLine { number: 4 }, "line 4 is not a known setting"),
        (InvalidConfig::OutOfRange(Key::WifiSsid), "WIFI_SSID must be 1 to 32 bytes"),
        (InvalidConfig::OutOfRange(Key::WifiPassword), "WIFI_PASSWORD must be 8 to 63 ASCII characters"),
        (InvalidConfig::OutOfRange(Key::Server), "SERVER must be a host name or an IPv4 address, and a port, like server.local:8792"),
    ];
    for (error, message) in messages {
        assert_eq!(error.to_string(), message);
    }
}
