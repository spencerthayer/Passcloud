use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{Id, ImportReport, Item, MasterKey, Result, Session, VaultFile, error::Error};

/// A vault folder: `vault.json` and `items/<id>.pc`.
///
/// Several programs can use one at the same time. Every write happens under a lock, after reading the
/// latest version, and replaces the file in one step.
#[derive(Debug, Clone)]
pub struct VaultDir(PathBuf);

impl VaultDir {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn exists(&self) -> bool {
        self.0.join("vault.json").exists()
    }

    /// Unlocks the vault, or starts an empty one if there is none. Writes nothing.
    pub fn open(&self, master: MasterKey) -> Result<Session> {
        let Some(header) = read(&self.0.join("vault.json"))? else { return Ok(Session::create(master)) };
        let mut session = Session::open(master, &header)?;
        self.load(&mut session)?;
        Ok(session)
    }

    /// When a file was last written to the vault, by any program. `None` if there is no vault.
    pub fn changed_at(&self) -> Option<SystemTime> {
        // Every write renames a new file into the folder, which changes the folder too.
        fs::metadata(self.0.join("items")).and_then(|folder| folder.modified()).ok()
    }

    /// Takes in what other programs have written since.
    pub fn reload(&self, session: &mut Session) -> Result<()> {
        match read(&self.0.join("vault.json"))? {
            // Another program is still creating it, and will write to it again.
            None => Ok(()),
            Some(header) => {
                self.join(session, &header)?;
                self.load(session)
            }
        }
    }

    /// Another program may have made this vault after we looked. Works if the master password is the same.
    fn join(&self, session: &mut Session, header: &str) -> Result<()> {
        if header == session.header_file().text { Ok(()) } else { session.rekey(header) }
    }

    pub fn save(&self, session: &mut Session, item: Item, now_ms: u64) -> Result<()> {
        let _lock = self.prepare(session)?;
        self.refresh(session, &item.id)?;
        self.write(&session.put(item, now_ms)?)
    }

    pub fn remove(&self, session: &mut Session, id: &Id, now_ms: u64) -> Result<()> {
        let _lock = self.prepare(session)?;
        self.refresh(session, id)?;
        self.write(&session.remove(id, now_ms)?)
    }

    pub fn import(&self, session: &mut Session, text: &str, now_ms: u64) -> Result<ImportReport> {
        // Check the backup against the current state before creating anything.
        let _lock = if self.exists() { Some(self.prepare(session)?) } else { None };
        self.load(session)?;
        let (report, files) = session.import(text, now_ms)?;
        let _new = if _lock.is_none() && !files.is_empty() { Some(self.prepare(session)?) } else { None };
        files.iter().try_for_each(|file| self.write(file))?;
        Ok(report)
    }

    /// Creates the vault if this is its first save, and locks it until the returned file is dropped.
    fn prepare(&self, session: &mut Session) -> Result<File> {
        create_private_dir(&self.0.join("items")).map_err(|e| failed("create", &self.0, &e))?;
        let path = self.0.join(".lock");
        let lock = private_file(&path, false).map_err(|e| failed("open", &path, &e))?;
        lock.lock().map_err(|e| failed("lock", &path, &e))?;
        match read(&self.0.join("vault.json"))? {
            None => self.write(&session.header_file())?,
            Some(header) => self.join(session, &header)?,
        }
        Ok(lock)
    }

    fn load(&self, session: &mut Session) -> Result<()> {
        let dir = self.0.join("items");
        let entries = match fs::read_dir(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries.map_err(|e| failed("read", &dir, &e))?,
        };
        for entry in entries {
            let name = entry.map_err(|e| failed("read", &dir, &e))?.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".pc")).and_then(|id| id.parse().ok());
            if let Some(id) = id {
                // One damaged file must not lock someone out of the rest. The session keeps a list.
                match self.refresh(session, &id) {
                    Ok(()) | Err(Error::DamagedItem(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    fn refresh(&self, session: &mut Session, id: &Id) -> Result<()> {
        match read(&self.0.join(format!("items/{id}.pc")))? {
            Some(text) => session.absorb(id.clone(), &text),
            None => Ok(()),
        }
    }

    fn write(&self, file: &VaultFile) -> Result<()> {
        write_private(&self.0.join(&file.path), file.text.as_bytes())
    }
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

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        // Not text at all: let the caller report it as damaged.
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(Some(String::new())),
        Err(e) => Err(failed("read", path, &e)),
    }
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
