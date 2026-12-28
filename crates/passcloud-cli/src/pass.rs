//! An existing `pass`, `gopass` or `passage` store, read where it is. Entries are decrypted by the system's
//! `gpg` or `age` when asked for, and nothing is ever written to the store.
//!
//! It is weaker than a vault: entry names and folders are plain file names, so it is always labelled as such.

use std::{
    collections::BTreeMap,
    env, fs,
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

use passcloud_app::now_ms;
use passcloud_core::{
    FieldDef, FieldValue, Item, Otp, Session, VaultStore, builtin,
    import::{self, Format},
};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
    Outcome,
    actions::deliver,
    args::{Deliver, PassStore},
    commands::print,
    records::plain,
    transfer,
};

/// Bytes of one decrypted entry.
const MAX_ENTRY: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 16;

struct Store {
    /// Canonical, so that links can be told apart by where they lead.
    root: PathBuf,
    identities: Option<PathBuf>,
}

fn home() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned())
}

fn set(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

fn encrypted(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "gpg" || e == "age")
}

impl Store {
    fn open(options: &PassStore) -> Outcome<Self> {
        let root = options
            .store
            .clone()
            .or_else(|| set("PASSWORD_STORE_DIR"))
            .or_else(|| Some(home()?.join(".password-store")))
            .ok_or("No home folder found. Use --store.")?;
        let root = fs::canonicalize(&root).map_err(|_| format!("There is no password store at {}.", root.display()))?;
        let identities = options
            .identity
            .clone()
            .or_else(|| set("PASSAGE_IDENTITIES_FILE"))
            .or_else(|| Some(home()?.join(".passage/identities")).filter(|path| path.is_file()));
        Ok(Self { root, identities })
    }

    /// Every entry by its name: the path in the store without `.gpg` or `.age`.
    fn entries(&self) -> Outcome<BTreeMap<String, PathBuf>> {
        let mut found = BTreeMap::new();
        let mut outside = 0;
        self.walk(&self.root, "", 0, &mut found, &mut outside)?;
        if outside > 0 {
            eprintln!("Left out {outside} links that lead outside the store.");
        }
        Ok(found)
    }

    fn walk(
        &self,
        folder: &Path,
        prefix: &str,
        depth: usize,
        found: &mut BTreeMap<String, PathBuf>,
        outside: &mut usize,
    ) -> Outcome {
        let problem = |e| format!("Could not read {}: {e}", folder.display());
        for entry in fs::read_dir(folder).map_err(problem)? {
            let entry = entry.map_err(problem)?;
            let file_name = entry.file_name().to_string_lossy().into_owned();
            // `.git`, `.gpg-id`, `.extensions` and the like are not entries.
            if file_name.starts_with('.') {
                continue;
            }
            let mut path = entry.path();
            if entry.file_type().map_err(problem)?.is_symlink() {
                match fs::canonicalize(&path) {
                    Ok(target) if target.starts_with(&self.root) => path = target,
                    _ => {
                        *outside += 1;
                        continue;
                    }
                }
            }
            if path.is_dir() {
                if depth < MAX_DEPTH {
                    self.walk(&path, &format!("{prefix}{file_name}/"), depth + 1, found, outside)?;
                }
            } else if encrypted(Path::new(&file_name)) {
                let stem = &file_name[..file_name.len() - 4];
                found.insert(format!("{prefix}{stem}"), path);
            }
            if found.len() > MAX_ENTRIES {
                return Err(format!("The store has more than {MAX_ENTRIES} entries.").into());
            }
        }
        Ok(())
    }

    /// The file of one entry, which has to be inside the store.
    fn file(&self, name: &str) -> Outcome<PathBuf> {
        let missing = || format!("There is no entry {name} in the store.");
        if !Path::new(name).components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(missing().into());
        }
        ["gpg", "age"]
            .iter()
            .filter_map(|extension| fs::canonicalize(self.root.join(format!("{name}.{extension}"))).ok())
            .find(|path| path.starts_with(&self.root) && path.is_file())
            .ok_or_else(|| missing().into())
    }

    fn decrypt(&self, path: &Path) -> Outcome<Zeroizing<Vec<u8>>> {
        let program = if path.extension().is_some_and(|e| e == "age") { "age" } else { "gpg" };
        let mut command = Command::new(program);
        if program == "age" {
            let identities =
                self.identities.as_ref().ok_or("Name the age identities of this store with --identity.")?;
            command.arg("--decrypt").arg("--identity").arg(identities);
        } else {
            command.args(["--quiet", "--batch", "--use-agent", "--decrypt"]);
        }
        // Its messages go to the terminal, and gpg-agent or age ask there for a passphrase themselves.
        let mut child =
            command.arg("--").arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| {
                match e.kind() {
                    ErrorKind::NotFound => format!("{program} is not installed."),
                    _ => format!("Could not run {program}: {e}"),
                }
            })?;
        let mut text = Zeroizing::new(Vec::with_capacity(4096));
        let read = child.stdout.take().expect("piped").take(MAX_ENTRY + 1).read_to_end(&mut text);
        let status = child.wait()?;
        read?;
        if text.len() as u64 > MAX_ENTRY {
            return Err(format!("{} is larger than 1 MiB.", path.display()).into());
        }
        if !status.success() {
            return Err(format!("{program} could not decrypt {}.", path.display()).into());
        }
        Ok(text)
    }
}

fn provider(path: &Path) -> &'static str {
    if path.extension().is_some_and(|e| e == "age") { "passage" } else { "pass" }
}

fn warn() {
    eprintln!(
        "Read from a pass store, which is weaker than a Passcloud vault: its entry names and folders are not \
         encrypted."
    );
}

pub fn list(options: &PassStore, as_json: bool) -> Outcome {
    let entries = Store::open(options)?.entries()?;
    if as_json {
        let rows: Vec<Value> =
            entries.iter().map(|(name, path)| json!({ "name": name, "provider": provider(path) })).collect();
        return print(&format!("{}\n", serde_json::to_string_pretty(&rows)?));
    }
    warn();
    print(&entries.keys().map(|name| format!("{name}\n")).collect::<String>())
}

/// A field of a decrypted entry, by ID or label.
fn field<'a>(item: &'a Item, wanted: &str) -> Option<(FieldDef, &'a Value)> {
    let login = builtin("login").map(|schema| schema.fields.as_slice()).unwrap_or_default();
    let wanted = match wanted {
        "otp" => "totp",
        "url" => "websites",
        other => other,
    };
    let def =
        login.iter().chain(&item.custom).find(|def| def.id == wanted || def.label.eq_ignore_ascii_case(wanted))?;
    match item.value(&def.id)? {
        FieldValue::Stored { value } => Some((def.clone(), value.reveal())),
        _ => None,
    }
}

pub fn get(options: &PassStore, name: &str, wanted: Option<&str>, to: &Deliver) -> Outcome {
    let store = Store::open(options)?;
    let path = store.file(name)?;
    let text = store.decrypt(&path)?;
    // Read as `import` would, so that a name means the same field before and after.
    let options = import::Options { filename: name, ..import::Options::default() };
    let imported = import::import(Format::Pass, &text, &options)?;
    let item = imported.items.iter().find(|item| item.kind == passcloud_core::ItemKind::Record);
    let item = item.ok_or_else(|| format!("{name} is empty."))?;
    let wanted = wanted.unwrap_or("password");
    let (def, value) = field(item, wanted).ok_or_else(|| {
        let have: Vec<&str> = item.fields.iter().map(|f| f.id.as_str()).collect();
        format!("{name} has no {wanted}. It has: {}.", have.join(", "))
    })?;
    let secret = Zeroizing::new(match value {
        Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join("\n"),
        other => plain(other),
    });
    warn();
    if def.id == "totp" {
        let otp = Otp::parse_uri(&secret).map_err(|_| "Not a valid one-time code address.")?;
        let code = otp.code(now_ms() / 1000);
        // A counter-based code moves on when read, and nothing is written to the store.
        if code.seconds_left.is_none() {
            return Err("This is a counter-based code. Import the entry to use it.".into());
        }
        return deliver(&code.digits, to, &format!("the code of {name}"));
    }
    deliver(&secret, to, &format!("the {} of {name}", def.label.to_lowercase()))
}

/// Brings entries into the vault: all of them, or those named, where a folder's name means what is in it.
pub fn import(dir: &VaultStore, session: &mut Session, options: &PassStore, names: &[String]) -> Outcome {
    let store = Store::open(options)?;
    let mut entries = store.entries()?;
    if !names.is_empty() {
        let under = |entry: &str, name: &str| {
            let name = name.trim_end_matches('/');
            entry.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if let Some(name) = names.iter().find(|name| !entries.keys().any(|entry| under(entry, name))) {
            return Err(format!("There is no entry {name} in the store.").into());
        }
        entries.retain(|entry, _| names.iter().any(|name| under(entry, name)));
    }
    if entries.is_empty() {
        return Err("The store has no entry.".into());
    }
    let mut texts = Vec::with_capacity(entries.len());
    for (name, path) in &entries {
        let bytes = store.decrypt(path)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| format!("{name} is not text."))?;
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        texts.push((format!("{name}.{extension}"), Zeroizing::new(text.to_owned())));
    }
    let imported = import::pass_entries(texts.iter().map(|(name, text)| (name.as_str(), text.as_str())))?;
    transfer::save(dir, session, imported)
}
