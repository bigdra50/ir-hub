use core::fmt;

/// Wi-Fi とサーバーの設定。パスワードをうっかり表示しないよう、Debug を付けない
pub struct NetworkConfig<'a> {
    /// 1〜32 バイト
    pub ssid: &'a str,
    /// WPA2 のパスワード。ASCII の 8〜63 文字
    pub password: &'a str,
    pub server: Server<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Server<'a> {
    /// 名前か IPv4 アドレス。ASCII の英数字と . と - の 1〜253 文字
    pub host: &'a str,
    /// 1 以上
    pub port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    WifiSsid,
    WifiPassword,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidConfig {
    Missing(Key),
    Repeated(Key),
    OutOfRange(Key),
    /// number は 1 から数えた行の番号
    UnknownLine { number: usize },
}

impl<'a> NetworkConfig<'a> {
    pub fn parse(text: &'a str) -> Result<Self, InvalidConfig> {
        let [mut ssid, mut password, mut server] = [None; 3];
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = entry(line).ok_or(InvalidConfig::UnknownLine { number: i + 1 })?;
            let slot = match key {
                Key::WifiSsid => &mut ssid,
                Key::WifiPassword => &mut password,
                Key::Server => &mut server,
            };
            if slot.replace(value).is_some() {
                return Err(InvalidConfig::Repeated(key));
            }
        }
        Ok(NetworkConfig {
            ssid: required(Key::WifiSsid, ssid, |ssid| (1..=32).contains(&ssid.len()).then_some(ssid))?,
            password: required(Key::WifiPassword, password, |password| {
                let printable = password.bytes().all(|byte| (b' '..=b'~').contains(&byte));
                (printable && (8..=63).contains(&password.len())).then_some(password)
            })?,
            server: required(Key::Server, server, Server::parse)?,
        })
    }
}

impl<'a> Server<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let (host, port) = text.split_once(':')?;
        let is_host = (1..=253).contains(&host.len()) && host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'));
        // u16 の parse は + の符号も受け取る
        let port = port.bytes().all(|byte| byte.is_ascii_digit()).then(|| port.parse().ok())??;
        (is_host && port != 0).then_some(Server { host, port })
    }
}

/// 値は最初の = の後のすべて。パスワードに含まれる空白や = や # をそのまま残す
fn entry(line: &str) -> Option<(Key, &str)> {
    let (name, value) = line.split_once('=')?;
    let key = [Key::WifiSsid, Key::WifiPassword, Key::Server].into_iter().find(|key| key.name() == name)?;
    Some((key, value))
}

fn required<'a, T>(key: Key, value: Option<&'a str>, parse: impl FnOnce(&'a str) -> Option<T>) -> Result<T, InvalidConfig> {
    parse(value.ok_or(InvalidConfig::Missing(key))?).ok_or(InvalidConfig::OutOfRange(key))
}

impl Key {
    const fn name(self) -> &'static str {
        match self {
            Key::WifiSsid => "WIFI_SSID",
            Key::WifiPassword => "WIFI_PASSWORD",
            Key::Server => "SERVER",
        }
    }

    const fn range(self) -> &'static str {
        match self {
            Key::WifiSsid => "1 to 32 bytes",
            Key::WifiPassword => "8 to 63 ASCII characters",
            Key::Server => "a host name or an IPv4 address, and a port, like server.local:8792",
        }
    }
}

impl fmt::Display for InvalidConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InvalidConfig::Missing(key) => write!(f, "{} is missing", key.name()),
            InvalidConfig::Repeated(key) => write!(f, "{} is repeated", key.name()),
            InvalidConfig::OutOfRange(key) => write!(f, "{} must be {}", key.name(), key.range()),
            InvalidConfig::UnknownLine { number } => write!(f, "line {number} is not a known setting"),
        }
    }
}

impl core::error::Error for InvalidConfig {}
