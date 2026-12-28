//! Where a vault's files are: a folder on disk, or whatever a host such as a browser offers.

use std::{
    any::Any,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::{Error, Id, Result, archive::MAX_ARCHIVE};

/// No vault file of ours comes near this.
pub(crate) const MAX_FILE: u64 = 16 * 1024 * 1024;

/// When the account folder and the header were last written. Only for comparing with itself; all zeros
/// where there is no vault.
pub type Stamp = [u64; 2];

/// The files of one vault, named `vault.json` and `items/<id>.pc`.
pub trait Files: Send + Sync {
    fn read(&self, path: &str) -> Result<Option<String>>;
    /// Replaces a file in one step: a failure leaves the old version.
    fn write(&self, path: &str, text: &str) -> Result<()>;
    fn item_ids(&self) -> Result<Vec<Id>>;
    /// Keeps other writers out until the result is dropped.
    fn lock(&self) -> Result<Box<dyn Any>>;
    fn stamp(&self) -> Stamp;
    /// Removes the vault.
    fn clear(&self) -> Result<()>;
    /// The whole place, for messages.
    fn location(&self) -> String;
}

/// A vault folder. Several programs can use one at the same time.
pub struct Folder(pub PathBuf);

impl Files for Folder {
    fn read(&self, path: &str) -> Result<Option<String>> {
        let path = self.0.join(path);
        let mut text = String::new();
        match File::open(&path).and_then(|file| file.take(MAX_FILE + 1).read_to_string(&mut text)) {
            // Too large or not text at all: let the caller report it as damaged.
            Ok(length) => Ok(Some(if length as u64 > MAX_FILE { String::new() } else { text })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(Some(String::new())),
            Err(e) => Err(failed("read", &path, &e)),
        }
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        let path = self.0.join(path);
        if let Some(parent) = path.parent() {
            create_private_dir(parent).map_err(|e| failed("create", parent, &e))?;
        }
        write_private(&path, text.as_bytes())
    }

    fn item_ids(&self) -> Result<Vec<Id>> {
        let dir = self.0.join("items");
        let entries = match fs::read_dir(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(|e| failed("read", &dir, &e))?,
        };
        let mut ids = Vec::new();
        for entry in entries {
            let name = entry.map_err(|e| failed("read", &dir, &e))?.file_name();
            ids.extend(name.to_str().and_then(|name| name.strip_suffix(".pc")).and_then(|id| id.parse::<Id>().ok()));
        }
        Ok(ids)
    }

    fn lock(&self) -> Result<Box<dyn Any>> {
        let items = self.0.join("items");
        create_private_dir(&items).map_err(|e| failed("create", &self.0, &e))?;
        let path = self.0.join(".lock");
        let lock = private_file(&path, false).map_err(|e| failed("open", &path, &e))?;
        lock.lock().map_err(|e| failed("lock", &path, &e))?;
        Ok(Box::new(lock))
    }

    fn stamp(&self) -> Stamp {
        // Every write renames a new file into its folder, which changes the folder too.
        ["items", "vault.json"].map(|name| {
            fs::metadata(self.0.join(name))
                .and_then(|file| file.modified())
                .ok()
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |since| since.as_nanos() as u64)
        })
    }

    /// Only what Passcloud wrote. The folder may hold other things.
    fn clear(&self) -> Result<()> {
        let header = self.0.join("vault.json");
        let mut paths = vec![header];
        paths.extend(self.item_ids()?.iter().map(|id| self.0.join(format!("items/{id}.pc"))));
        for path in paths {
            match fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(failed("remove", &path, &e)),
                _ => {}
            }
        }
        Ok(())
    }

    fn location(&self) -> String {
        self.0.display().to_string()
    }
}

/// Reads a backup or profile file someone chose, without first taking in whatever size it is.
pub fn read_backup(path: &Path) -> Result<String> {
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_ARCHIVE as u64 + 1).read_to_string(&mut text))
        .map_err(|e| failed("read", path, &e))?;
    if text.len() > MAX_ARCHIVE { Err(Error::NotABackup) } else { Ok(text) }
}

/// Replaces a file in one step, readable only by its owner, so a crash leaves the old version or the new one.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", Id::random()));
    let result = private_file(&temporary, true)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&temporary, path));
    result.map_err(|e| {
        let _ = fs::remove_file(&temporary);
        failed("write", path, &e)
    })
}

fn failed(action: &str, path: &Path, e: &io::Error) -> Error {
    Error::Io(format!("Could not {action} {}: {e}", path.display()))
}

fn private_file(path: &Path, new: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).create_new(new).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}
