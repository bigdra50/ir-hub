use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::Remotes;

/// 登録した信号を入れたファイル。このプロセスだけが書く
pub struct Store {
    path: PathBuf,
    remotes: Remotes,
}

impl Store {
    /// ファイルが無ければ空。読めないファイルは誤りにする。空として扱うと、次の save で消してしまう
    pub fn open(path: &Path) -> io::Result<Store> {
        let remotes = match fs::read_to_string(path) {
            Ok(text) => Remotes::from_json(&text)?,
            Err(e) if e.kind() == ErrorKind::NotFound => Remotes::default(),
            Err(e) => return Err(e),
        };
        Ok(Store { path: path.into(), remotes })
    }

    pub fn remotes(&self) -> &Remotes {
        &self.remotes
    }

    /// 誤りなら、remotes は変わらない
    pub fn save(&mut self, remotes: Remotes) -> io::Result<()> {
        // 書いている途中で止まっても、前のファイルが残るように、別の名前で書いてから置き換える
        let new = self.path.with_extension("json.new");
        let mut file = File::create(&new)?;
        file.write_all(remotes.to_json().as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&new, &self.path)?;
        self.remotes = remotes;
        Ok(())
    }
}
