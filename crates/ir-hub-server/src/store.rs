use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::{Home, HomeError};

/// Home を入れたファイル。このプロセスだけが書く
pub struct Store {
    path: PathBuf,
    home: Home,
}

#[derive(Debug)]
pub enum UpdateError {
    Rejected(HomeError),
    Io(io::Error),
}

impl Store {
    /// ファイルが無ければ空。読めないファイルは誤りにする。空として扱うと、次の update で消してしまう
    pub fn open(path: &Path) -> io::Result<Store> {
        let home = match fs::read_to_string(path) {
            Ok(text) => Home::from_json(&text)?,
            Err(e) if e.kind() == ErrorKind::NotFound => Home::default(),
            Err(e) => return Err(e),
        };
        Ok(Store { path: path.into(), home })
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    /// ファイルに書けてから home を変える。誤りなら、どちらも変わらない
    pub fn update<T>(&mut self, change: impl FnOnce(&mut Home) -> Result<T, HomeError>) -> Result<T, UpdateError> {
        let mut home = self.home.clone();
        let value = change(&mut home).map_err(UpdateError::Rejected)?;
        self.write(&home).map_err(UpdateError::Io)?;
        self.home = home;
        Ok(value)
    }

    fn write(&self, home: &Home) -> io::Result<()> {
        // 書いている途中で止まっても、前のファイルが残るように、別の名前で書いてから置き換える
        let new = self.path.with_extension("json.new");
        let mut file = File::create(&new)?;
        file.write_all(home.to_json().as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&new, &self.path)
    }
}
