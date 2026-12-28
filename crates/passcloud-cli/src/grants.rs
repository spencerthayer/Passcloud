//! What AI agents may do over `passcloud mcp`: a list this device keeps, which only the user edits and which
//! starts empty.
//!
//! It is sealed with the vault key, so a program that can write files but does not know the master password
//! cannot add to it.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
};

use passcloud_core::{Display, Files, Folder, Id, Item, Session};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    Outcome,
    args::{McpGrant, McpRevoke},
    commands::print,
    records::{self, resolve},
    refs::{self, SCHEME},
};

/// The name the file is sealed under.
const SEALED_AS: &str = "mcp-grants";
/// The variables a command gets as they were when it was granted. Nothing comes from whoever starts the server.
const INHERITED: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "PATH",
    "SHELL",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    // Windows programs do not start without these.
    "SystemRoot",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "PATHEXT",
    "ComSpec",
];

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Grants {
    all_metadata: bool,
    metadata: BTreeSet<Id>,
    /// The record and its one-time code field.
    pub totp: BTreeMap<Id, String>,
    /// Commands by the name an agent runs them under.
    pub run: BTreeMap<String, Run>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub program: String,
    pub arguments: Vec<String>,
    pub folder: String,
    /// Environment variable to the value it is given.
    pub env: BTreeMap<String, Source>,
    pub inherited: BTreeMap<String, String>,
    /// Whether the agent gets what the command prints, with the secrets blanked.
    pub output: bool,
    pub timeout_seconds: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Source {
    pub record: Id,
    pub field: String,
    pub part: Option<String>,
}

impl Grants {
    /// Whether an agent may know that a record is there.
    pub fn sees(&self, id: &Id) -> bool {
        self.all_metadata
            || self.metadata.contains(id)
            || self.totp.contains_key(id)
            || self.run.values().any(|run| run.env.values().any(|source| source.record == *id))
    }

    /// The grants of this vault on this device. None at all until the user gives one.
    pub fn load(session: &Session) -> Outcome<Self> {
        let (folder, name) = place(session)?;
        let Some(text) = folder.read(&name)? else { return Ok(Self::default()) };
        let changed = "The grants file was changed outside Passcloud, or is from before a rekey. \
                       `passcloud mcp revoke all` clears it.";
        let plain = session.open_local(SEALED_AS, &text).ok_or(changed)?;
        serde_json::from_slice(&plain).map_err(|_| changed.into())
    }

    fn save(&self, session: &Session) -> Outcome {
        let (folder, name) = place(session)?;
        folder.write(&name, &session.seal_local(SEALED_AS, &serde_json::to_vec(self)?))?;
        Ok(())
    }
}

/// Beside what else this device keeps, never in the vault folder, so that syncing cannot carry a grant.
fn place(session: &Session) -> Outcome<(Folder, String)> {
    let state = env::var_os("PASSCLOUD_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(directories::ProjectDirs::from("", "", "passcloud")?.data_local_dir().to_owned()))
        .ok_or("There is nowhere to keep grants on this device.")?;
    Ok((Folder(state.join("mcp")), session.header().profile.profile_id.to_string()))
}

/// The one-time code field of a record that agents may read: a time-based one, since a counter-based code
/// moves on each time.
fn code_field(session: &Session, item: &Item, wanted: Option<&str>) -> Outcome<String> {
    let def = match wanted {
        Some(wanted) => records::field(session, item, wanted)?.0,
        None => session
            .defs(item)
            .into_iter()
            .find(|def| def.display() == Display::Otp && item.value(&def.id).is_some())
            .ok_or_else(|| format!("{} has no one-time code.", item.title))?,
    };
    if def.display() != Display::Otp {
        return Err(format!("{} is not a one-time code.", def.label).into());
    }
    if records::read(session, item, &def, None)?.seconds_left.is_none() {
        return Err("Agents are not given counter-based codes.".into());
    }
    Ok(def.id)
}

/// The program as a full path, found the way the shell would find it, so that nothing else can take its place.
fn program(name: &str, folder: &Path) -> Outcome<PathBuf> {
    let runs = |path: &PathBuf| {
        #[cfg(unix)]
        return std::os::unix::fs::PermissionsExt::mode(&match path.metadata() {
            Ok(found) if found.is_file() => found.permissions(),
            _ => return false,
        }) & 0o111
            != 0;
        #[cfg(not(unix))]
        return path.is_file();
    };
    let found = if Path::new(name).components().count() > 1 {
        Some(folder.join(name)).filter(runs)
    } else {
        env::var_os("PATH").and_then(|path| {
            env::split_paths(&path)
                .flat_map(|dir| {
                    let plain = dir.join(name);
                    let windows = cfg!(windows).then(|| dir.join(format!("{name}.exe")));
                    [Some(plain), windows].into_iter().flatten()
                })
                .find(runs)
        })
    };
    let found = found.ok_or_else(|| format!("There is no program {name} to run."))?;
    Ok(std::path::absolute(found)?)
}

fn variable_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn source(session: &Session, reference: &str) -> Outcome<Source> {
    let path = reference.strip_prefix(SCHEME).ok_or_else(|| format!("Write --env NAME={SCHEME}record/field."))?;
    let (item, def, part) = refs::reference(session, path)?;
    let taken = records::read(session, item, &def, part.as_deref())?;
    if def.display() == Display::Otp && part.is_none() && taken.seconds_left.is_none() {
        return Err("Agents' commands are not given counter-based codes.".into());
    }
    Ok(Source { record: item.id.clone(), field: def.id, part })
}

pub fn grant(session: &Session, what: McpGrant) -> Outcome {
    let mut grants = Grants::load(session)?;
    match what {
        McpGrant::Metadata { records, all } => {
            grants.all_metadata |= all;
            for record in &records {
                grants.metadata.insert(resolve(session, record)?.id.clone());
            }
            grants.save(session)?;
            eprintln!(
                "Agents may now see the names, sites, tags and field names of {}, but no values.",
                if all { "every record".into() } else { records.join(", ") }
            );
        }
        McpGrant::Totp { record, field } => {
            let item = resolve(session, &record)?;
            let field = code_field(session, item, field.as_deref())?;
            grants.totp.insert(item.id.clone(), field);
            grants.save(session)?;
            eprintln!("Agents may now get the current one-time code of {}.", item.title);
        }
        McpGrant::Run { name, env: variables, cwd, output, timeout, command } => {
            let named = name.len() <= 64
                && !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
            if !named {
                return Err("Name it with small letters, digits, - and _.".into());
            }
            let mut given = BTreeMap::new();
            for variable in &variables {
                let (variable, reference) =
                    variable.split_once('=').ok_or_else(|| format!("Write --env NAME={SCHEME}record/field."))?;
                if !variable_name(variable) {
                    return Err(format!("{variable:?} is not a name for an environment variable.").into());
                }
                given.insert(variable.to_owned(), source(session, reference)?);
            }
            let folder = match cwd {
                Some(folder) => folder,
                None => env::current_dir()?,
            };
            let folder = std::path::absolute(&folder)?;
            if !folder.is_dir() {
                return Err(format!("{} is not a folder.", folder.display()).into());
            }
            let (first, arguments) = command.split_first().ok_or("Name a program after `--`.")?;
            let program = program(first, &folder)?;
            let text = |path: PathBuf| path.into_os_string().into_string().map_err(|_| "That path is not text.");
            let run = Run {
                program: text(program)?,
                arguments: arguments.to_vec(),
                folder: text(folder)?,
                env: given,
                inherited: INHERITED
                    .iter()
                    .filter_map(|name| Some(((*name).to_owned(), env::var(name).ok()?)))
                    .collect(),
                output,
                timeout_seconds: timeout,
            };
            eprintln!(
                "Agents may now run {name}: {} in {}, exactly as written. Do not grant a command that runs files \
                 an agent can change, or that could send its secrets somewhere.",
                line(&run),
                run.folder
            );
            grants.run.insert(name, run);
            grants.save(session)?;
        }
    }
    Ok(())
}

/// A record to take a grant from, which may be gone by now and named by its ID.
fn granted(session: &Session, record: &str) -> Outcome<Id> {
    match record.parse::<Id>() {
        Ok(id) => Ok(id),
        Err(_) => Ok(resolve(session, record)?.id.clone()),
    }
}

pub fn revoke(session: &Session, what: McpRevoke) -> Outcome {
    // Clearing everything has to work when the file cannot be read.
    if matches!(what, McpRevoke::All) {
        Grants::default().save(session)?;
        eprintln!("Agents may do nothing now.");
        return Ok(());
    }
    let mut grants = Grants::load(session)?;
    let had = match what {
        McpRevoke::Metadata { records, all } => {
            let mut had = all && (grants.all_metadata || !grants.metadata.is_empty());
            if all {
                grants.all_metadata = false;
                grants.metadata.clear();
            }
            for record in &records {
                had |= grants.metadata.remove(&granted(session, record)?);
            }
            had
        }
        McpRevoke::Totp { record } => grants.totp.remove(&granted(session, &record)?).is_some(),
        McpRevoke::Run { name } => grants.run.remove(&name).is_some(),
        McpRevoke::All => unreachable!("handled above"),
    };
    if !had {
        return Err("There is no such grant.".into());
    }
    grants.save(session)?;
    eprintln!("Revoked.");
    Ok(())
}

/// The command as written.
pub fn line(run: &Run) -> String {
    let quoted = |part: &String| {
        if part.is_empty() || part.chars().any(|c| c.is_whitespace() || "\"'$\\`;&|<>()*?".contains(c)) {
            format!("'{}'", part.replace('\'', r"'\''"))
        } else {
            part.clone()
        }
    };
    std::iter::once(&run.program).chain(&run.arguments).map(quoted).collect::<Vec<_>>().join(" ")
}

/// A record's title, or its ID when it is gone.
pub fn title(session: &Session, id: &Id) -> String {
    session.get(id).map_or_else(|| id.to_string(), |item| item.title.clone())
}

/// `passcloud://title/field`, as it was granted.
pub fn reference(session: &Session, source: &Source) -> String {
    let title = title(session, &source.record).replace('%', "%25").replace('/', "%2F");
    let part = source.part.as_ref().map(|part| format!(".{part}")).unwrap_or_default();
    format!("{SCHEME}{title}/{}{part}", source.field)
}

pub fn list(session: &Session, as_json: bool) -> Outcome {
    let grants = Grants::load(session)?;
    let seen: Vec<String> = grants.metadata.iter().map(|id| title(session, id)).collect();
    let codes: Vec<String> = grants.totp.keys().map(|id| title(session, id)).collect();
    if as_json {
        let run: BTreeMap<&String, serde_json::Value> = grants
            .run
            .iter()
            .map(|(name, run)| {
                let env: BTreeMap<&String, String> =
                    run.env.iter().map(|(name, source)| (name, reference(session, source))).collect();
                let row = json!({
                    "program": run.program,
                    "arguments": run.arguments,
                    "folder": run.folder,
                    "env": env,
                    "output": run.output,
                    "timeoutSeconds": run.timeout_seconds,
                });
                (name, row)
            })
            .collect();
        let row = json!({ "allMetadata": grants.all_metadata, "metadata": seen, "totp": codes, "run": run });
        return print(&format!("{}\n", serde_json::to_string_pretty(&row)?));
    }
    if !grants.all_metadata && seen.is_empty() && codes.is_empty() && grants.run.is_empty() {
        eprintln!("Agents may do nothing. `passcloud mcp grant` allows something.");
        return Ok(());
    }
    let mut text = String::new();
    if grants.all_metadata {
        text.push_str("metadata  every record\n");
    } else if !seen.is_empty() {
        text.push_str(&format!("metadata  {}\n", seen.join(", ")));
    }
    if !codes.is_empty() {
        text.push_str(&format!("totp      {}\n", codes.join(", ")));
    }
    for (name, run) in &grants.run {
        let env: Vec<String> =
            run.env.iter().map(|(name, source)| format!("{name}={}", reference(session, source))).collect();
        let output = if run.output { ", output returned" } else { "" };
        text.push_str(&format!(
            "run       {name}: {}\n            in {}, {}s{output}, with {}\n",
            line(run),
            run.folder,
            run.timeout_seconds,
            env.join(" ")
        ));
    }
    print(&text)
}
