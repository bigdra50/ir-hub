use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::SendableSignal;

pub const MAX_NAME_CHARS: usize = 40;

/// リモコンかボタンの名前。1〜MAX_NAME_CHARS 文字で、制御文字と、両端の空白を含まない。
/// `.` と `..` は URL の中で別の意味になるので使えない
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidName;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    name: Name,
    #[serde(rename = "durations_us")]
    signal: SendableSignal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remote {
    name: Name,
    buttons: Vec<Button>,
}

/// 登録した信号（R1）
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RemotesFile")]
pub struct Remotes {
    remotes: Vec<Remote>,
}

/// R1 を確かめる前の Remotes
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemotesFile {
    remotes: Vec<Remote>,
}

impl Button {
    pub fn name(&self) -> &Name {
        &self.name
    }

    pub fn signal(&self) -> &SendableSignal {
        &self.signal
    }
}

impl Remote {
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// 1 つ以上
    pub fn buttons(&self) -> &[Button] {
        &self.buttons
    }
}

impl Remotes {
    pub fn iter(&self) -> impl Iterator<Item = &Remote> {
        self.remotes.iter()
    }

    pub fn get(&self, remote: &Name, button: &Name) -> Option<&SendableSignal> {
        let remote = self.remotes.iter().find(|r| &r.name == remote)?;
        remote.buttons.iter().find(|b| &b.name == button).map(Button::signal)
    }

    #[must_use]
    pub fn put(&self, remote: &Name, button: &Name, signal: SendableSignal) -> Remotes {
        let button = Button { name: button.clone(), signal };
        let mut remotes = self.remotes.clone();
        match remotes.iter_mut().find(|r| &r.name == remote) {
            Some(remote) => match remote.buttons.iter_mut().find(|b| b.name == button.name) {
                Some(old) => *old = button,
                None => remote.buttons.push(button),
            },
            None => remotes.push(Remote { name: remote.clone(), buttons: vec![button] }),
        }
        Remotes { remotes }
    }

    #[must_use]
    pub fn remove(&self, remote: &Name, button: &Name) -> Option<Remotes> {
        self.get(remote, button)?;
        let mut remotes = self.remotes.clone();
        for r in remotes.iter_mut().filter(|r| &r.name == remote) {
            r.buttons.retain(|b| &b.name != button);
        }
        remotes.retain(|r| !r.buttons.is_empty());
        Some(Remotes { remotes })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("名前と数だけなので、必ず JSON にできる")
    }

    pub fn from_json(text: &str) -> Result<Remotes, serde_json::Error> {
        serde_json::from_str(text)
    }
}

impl TryFrom<RemotesFile> for Remotes {
    type Error = String;

    fn try_from(RemotesFile { remotes }: RemotesFile) -> Result<Remotes, String> {
        if let Some(name) = repeated(remotes.iter().map(Remote::name)) {
            return Err(format!("リモコン {name} が 2 つある"));
        }
        for Remote { name, buttons } in &remotes {
            if buttons.is_empty() {
                return Err(format!("リモコン {name} にボタンが無い"));
            }
            if let Some(button) = repeated(buttons.iter().map(Button::name)) {
                return Err(format!("リモコン {name} にボタン {button} が 2 つある"));
            }
        }
        Ok(Remotes { remotes })
    }
}

fn repeated<'a>(names: impl Iterator<Item = &'a Name>) -> Option<&'a Name> {
    let names: Vec<&Name> = names.collect();
    names.iter().enumerate().find(|(i, name)| names[..*i].contains(name)).map(|(_, name)| *name)
}

impl Name {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Name {
    type Err = InvalidName;

    fn from_str(text: &str) -> Result<Name, InvalidName> {
        let valid = (1..=MAX_NAME_CHARS).contains(&text.chars().count()) && text.trim() == text && !text.contains(char::is_control) && text != "." && text != "..";
        valid.then(|| Name(text.into())).ok_or(InvalidName)
    }
}

impl TryFrom<String> for Name {
    type Error = InvalidName;

    fn try_from(text: String) -> Result<Name, InvalidName> {
        text.parse()
    }
}

impl From<Name> for String {
    fn from(name: Name) -> String {
        name.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for InvalidName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "名前は 1〜{MAX_NAME_CHARS} 文字で、両端の空白と改行を含まない（. と .. は使えない）")
    }
}
