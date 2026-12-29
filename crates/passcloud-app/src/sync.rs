//! Keeping one vault on several devices: through a folder a service syncs, such as iCloud Drive, Dropbox,
//! Google Drive or Syncthing, or through git. `docs/sync.md` says what this does and does not protect against.
//!
//! Item files are only ever merged by the vault, never as text, and nothing is written that the vault could
//! not open. Git does the transport and keeps the history; the credentials are git's own.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use passcloud_core::{
    Attachment, Files, Folder, Header, Id, Item, ItemKind, Keys, RecoverySecret, Session, VaultStore,
};

const HEADER: &str = "vault.json";
/// Only the encrypted vault goes into a repository.
const IGNORE: &str = "# Only the encrypted vault goes into this repository.\n*\n!.gitignore\n!vault.json\n!items/\n\
                      !items/*.pc\n!attachments/\n!attachments/*.pc\n";
/// How often a push is tried again when another device pushed in between.
const ATTEMPTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// This platform cannot do it.
    Unavailable(&'static str),
    /// The vault's keys were changed on another device. Call again with [`Access::master`].
    NeedsMaster,
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable(why) => why,
            Self::NeedsMaster => {
                "The vault's keys were changed on another device. Type your master password to take the change."
            }
            Self::Failed(message) => message,
        })
    }
}

impl std::error::Error for Error {}

impl From<passcloud_core::Error> for Error {
    fn from(e: passcloud_core::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

type Result<T, E = Error> = std::result::Result<T, E>;

fn failed(message: impl Into<String>) -> Error {
    Error::Failed(message.into())
}

fn unreadable(path: &Path, e: &std::io::Error) -> Error {
    failed(format!("Could not use {}: {e}", path.display()))
}

/// Whether a vault folder can be shared with a sync service here.
pub fn folder_support() -> std::result::Result<(), &'static str> {
    if cfg!(target_arch = "wasm32") {
        Err("The web app and extension keep the vault in the browser and cannot sync it. Move it with an export.")
    } else {
        Ok(())
    }
}

/// Whether git sync can run here. It runs the system's `git`.
pub fn git_support() -> std::result::Result<(), &'static str> {
    if cfg!(target_os = "ios") {
        Err("Git sync is not available on iPhone and iPad.")
    } else if cfg!(target_arch = "wasm32") {
        Err("Git sync is not available in the web app and extension.")
    } else {
        Ok(())
    }
}

/// What a sync may use. The default asks for nothing.
#[derive(Clone, Copy, Default)]
pub struct Access<'a> {
    /// The master password and recovery secret. Only needed to accept keys changed on another device.
    pub master: Option<(&'a str, Option<&'a RecoverySecret>)>,
    /// Whether git may ask for a user name or password at the terminal.
    pub prompt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Take in the repository's changes, then send this device's.
    Both,
    /// Only take them in.
    Pull,
    /// Only send, which needs everything in the repository to be here already.
    Push,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Items of this folder that now hold something else.
    pub changed: usize,
    /// Conflict copies of a sync service merged and removed.
    pub copies: usize,
    pub conflicts: Vec<Conflict>,
    /// What is not all here yet or does not open, and was left as it is.
    pub waiting: Vec<String>,
    /// This device's changes were pushed.
    pub sent: bool,
    /// The vault's keys were changed on another device: lock, and unlock again.
    pub rekeyed: bool,
}

/// A record two devices changed without seeing each other's change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub id: Id,
    pub title: String,
    pub what: Clash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash {
    /// The newer edit is the record; the older one is in its history.
    BothEdited,
    /// Deleted for good on one device, changed earlier on another: it stays deleted.
    DeletionKept,
    /// Changed on one device after it was deleted on another: it stays.
    EditKept,
}

impl Report {
    /// What happened, in sentences for the user.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![match self.changed {
            0 => "Nothing new for this device.".into(),
            1 => "Took in changes to 1 item.".into(),
            n => format!("Took in changes to {n} items."),
        }];
        match self.copies {
            0 => {}
            1 => lines.push("Merged 1 conflict copy.".into()),
            n => lines.push(format!("Merged {n} conflict copies.")),
        }
        lines.extend(self.conflicts.iter().map(|conflict| {
            let what = match conflict.what {
                Clash::BothEdited => {
                    "changed on two devices. The newer edit was kept; the older one is in its history."
                }
                Clash::DeletionKept => "deleted on one device and changed on another. The later deletion was kept.",
                Clash::EditKept => "deleted on one device and changed on another. The later change was kept.",
            };
            format!("{}: {what}", conflict.title)
        }));
        lines.extend(self.waiting.iter().cloned());
        if self.sent {
            lines.push("Sent this device's changes.".into());
        }
        if self.rekeyed {
            lines.push("The vault's keys were changed on another device. Lock and unlock again.".into());
        }
        lines
    }

    /// Adds a line for every attached file whose content is not all here. It reads and checks them all.
    pub fn check_attachments(&mut self, session: &Session) {
        for missing in session.missing_attachments() {
            let title = session.held(&missing.item).map_or("", |item| item.title.as_str());
            self.wait(format!("The file {} of {title} is not all here yet.", missing.attachment.file_name()));
        }
    }

    fn wait(&mut self, line: String) {
        if !self.waiting.contains(&line) {
            self.waiting.push(line);
        }
    }
}

/// Where a vault's repository stands, as of the last fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The address of `origin`, empty without one.
    pub remote: String,
    pub branch: String,
    /// Files changed since the last commit.
    pub uncommitted: usize,
    /// Commits to send.
    pub ahead: usize,
    /// Commits to take in.
    pub behind: usize,
}

/// Merges the conflict copies a sync service left in the vault folder, and takes in what it delivered.
/// Uses no network. Safe to run while files are still arriving: what does not open yet is left for later.
pub fn settle(store: &VaultStore, session: &mut Session, folder: &Path, access: &Access) -> Result<Report> {
    folder_support().map_err(Error::Unavailable)?;
    store.reload(session)?;
    let files = Folder(folder.to_owned());
    let mut report = Report::default();
    let mut needs_master = false;
    {
        let _lock = files.lock()?;
        let found = scan(folder)?;
        found.waiting.into_iter().for_each(|line| report.wait(line));
        for (id, path) in found.items {
            settle_item(session, &files, &id, &path, &mut report)?;
        }
        if !found.chunks.is_empty() {
            settle_chunks(session, &files, found.chunks, &mut report)?;
        }
        if !found.headers.is_empty() {
            needs_master = settle_headers(session, &files, found.headers, access, &mut report)?;
        }
    }
    if !report.rekeyed {
        // Brings this device's mirror up to date.
        store.reload(session)?;
    }
    note_unreadable(session, &mut report);
    if needs_master { Err(Error::NeedsMaster) } else { Ok(report) }
}

/// [`settle`], then, in a git repository, takes in and sends changes as `direction` says.
pub fn sync(
    store: &VaultStore,
    session: &mut Session,
    folder: &Path,
    access: &Access,
    direction: Direction,
) -> Result<Report> {
    git_support().map_err(Error::Unavailable)?;
    let git = Git::open(folder, access.prompt)?;
    let branch = git.branch()?;
    let mut report = settle(store, session, folder, access)?;
    let files = Folder(folder.to_owned());
    {
        let _lock = files.lock()?;
        git.record(session, &files)?;
    }
    let upstream = format!("refs/remotes/origin/{branch}");
    for attempt in 1.. {
        git.run(&["fetch", "-q", "--prune", "origin"])?;
        if direction != Direction::Push {
            git.merge(session, &files, &upstream, access, &mut report)?;
        }
        if direction == Direction::Pull {
            break;
        }
        let theirs = git.commit_of(&upstream)?;
        if let Some(theirs) = &theirs {
            if git.commit_of("HEAD")?.as_ref() == Some(theirs) {
                break;
            }
            if !git.check(&["merge-base", "--is-ancestor", theirs, "HEAD"])? {
                return Err(failed("The repository has changes this device does not. Sync, rather than only push."));
            }
        }
        let refspec = format!("HEAD:refs/heads/{branch}");
        let pushed = git.output(&["push", "-q", "origin", &refspec], None)?;
        if pushed.status.success() {
            report.sent = true;
            break;
        }
        // Again only if another device got there first.
        git.run(&["fetch", "-q", "--prune", "origin"])?;
        if direction == Direction::Push || attempt == ATTEMPTS || git.commit_of(&upstream)? == theirs {
            return Err(git_failed(&pushed));
        }
    }
    if !report.rekeyed {
        store.reload(session)?;
    }
    note_unreadable(session, &mut report);
    report.check_attachments(session);
    let mut seen = BTreeSet::new();
    report.conflicts.retain(|conflict| seen.insert(conflict.id.clone()));
    Ok(report)
}

/// Whether the vault folder is a repository that [`sync`] can use.
pub fn is_git(folder: &Path) -> bool {
    git_support().is_ok() && folder.join(".git").exists()
}

/// Accepts a GitHub owner/name, never a URL or CLI option.
pub(crate) fn github_repository(name: &str) -> Result<()> {
    let valid = name.split_once('/').is_some_and(|(owner, repo)| {
        !owner.is_empty()
            && owner.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && !owner.starts_with('-')
            && !repo.is_empty()
            && !matches!(repo, "." | "..")
            && !repo.to_ascii_lowercase().ends_with(".git")
            && repo.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    });
    if valid { Ok(()) } else { Err(failed("Enter a GitHub owner and repository name, like alice/passcloud-vault.")) }
}

/// Resolve an absolute path so Git can use the same executable even without the shell's PATH.
pub(crate) fn github_cli() -> Result<PathBuf> {
    git_support().map_err(Error::Unavailable)?;
    let name = if cfg!(windows) { "gh.exe" } else { "gh" };
    // Finder-launched apps may not inherit the shell's Homebrew PATH.
    let homebrew: &[&str] =
        if cfg!(target_os = "macos") { &["/opt/homebrew/bin/gh", "/usr/local/bin/gh"] } else { &[] };
    let path = env::var_os("PATH");
    let candidates = path.iter().flat_map(env::split_paths).map(|dir| dir.join(name));
    for program in candidates.chain(homebrew.iter().map(PathBuf::from)) {
        let Ok(info) = program.metadata() else { continue };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if info.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        if info.is_file() {
            return std::path::absolute(program).map_err(|e| failed(format!("Could not locate GitHub CLI: {e}")));
        }
    }
    Err(failed(
        "Install GitHub CLI from https://cli.github.com/ (on macOS with Homebrew: brew install gh). \
         Reopen Passcloud and choose Sign in to GitHub… in Sync.",
    ))
}

pub(crate) fn github_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env_remove("CLICOLOR_FORCE")
        .env_remove("GH_FORCE_TTY")
        .env_remove("GH_DEBUG")
        .env_remove("GH_REPO")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

fn github_git_helper(program: &Path) -> Result<String> {
    let path =
        program.to_str().ok_or_else(|| failed("Install GitHub CLI in a folder whose path can be written as UTF-8."))?;
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    // Git executes a ! helper through its shell. Quote the executable as one argument.
    Ok(format!("!'{}' auth git-credential", path.replace('\'', "'\\''")))
}

/// Creates an empty private GitHub repository, then configures a local vault repository for it.
pub(crate) fn create_github_repository(folder: &Path, name: &str) -> Result<String> {
    git_support().map_err(Error::Unavailable)?;
    github_repository(name)?;
    if folder.join(".git").exists() {
        return Err(failed("This vault already has a git repository. Use Change the repository instead."));
    }
    let program = github_cli()?;
    let helper = github_git_helper(&program)?;
    let version = run(git(false).arg("--version"), None)?;
    if !version.status.success() {
        return Err(git_failed(&version));
    }

    // No vault paths, files or credentials are passed to the creation command.
    let created = github_command(&program)
        .args(["repo", "create", name, "--private"])
        .stderr(Stdio::null())
        .status()
        .map_err(|e| failed(format!("Could not start GitHub CLI: {e}")))?;
    if created.code() == Some(4) {
        return Err(failed("Choose Sign in to GitHub… in Sync, then try again."));
    }
    if !created.success() {
        return Err(failed(format!(
            "GitHub could not create {name}. Check the account's permissions and whether the name is taken. \
             Try Sign in to GitHub… again if your sign-in expired. If the private repository already exists, \
             use Connect a git repository."
        )));
    }

    let url = format!("https://github.com/{name}.git");
    let setup = || {
        let repository = Git::initialize(folder, "main", false)?;
        repository.set_github_helper(&url, &helper)?;
        repository.run(&["remote", "add", "origin", &url])
    };
    setup().map_err(|e| {
        failed(format!(
            "Created {url}, but could not set up the vault's local git repository. \
             Fix the local git error and use Connect a git repository with this URL.\n\n{e}"
        ))
    })?;
    Ok(url)
}

/// Makes the vault folder a repository that syncs with `url`, and syncs. A repository that already holds a
/// copy of this vault is merged; one that holds another vault is refused.
pub fn connect(
    store: &VaultStore,
    session: &mut Session,
    folder: &Path,
    url: &str,
    branch: &str,
    access: &Access,
) -> Result<Report> {
    git_support().map_err(Error::Unavailable)?;
    check_url(url)?;
    store.reload(session)?;
    let repository = if folder.join(".git").exists() {
        Git::open(folder, access.prompt)?
    } else {
        Git::initialize(folder, branch, access.prompt)?
    };
    let known = repository.output(&["remote", "get-url", "origin"], None)?.status.success();
    repository.run(&["remote", if known { "set-url" } else { "add" }, "origin", url])?;
    sync(store, session, folder, access, Direction::Both)
}

/// Makes a vault folder from a repository. Unlocking it is what tells whose it is.
pub fn clone(url: &str, folder: &Path, prompt: bool) -> Result<()> {
    git_support().map_err(Error::Unavailable)?;
    check_url(url)?;
    let existed = folder.exists();
    if existed && fs::read_dir(folder).map_err(|e| unreadable(folder, &e))?.next().is_some() {
        return Err(failed(format!("{} is not empty. Clone into a new folder.", folder.display())));
    }
    private_dir(folder).map_err(|e| unreadable(folder, &e))?;
    let cloned = run(git(prompt).args(["clone", "-q", "--"]).arg(url).arg(folder), None)?;
    let holds_vault = || fs::read_to_string(folder.join(HEADER)).is_ok_and(|text| Header::parse(&text).is_ok());
    if cloned.status.success() && (holds_vault() || check_out_vault(folder, prompt).is_ok() && holds_vault()) {
        return Ok(());
    }
    // Everything in the folder came from the clone.
    if !existed {
        let _ = fs::remove_dir_all(folder);
    } else if let Ok(entries) = fs::read_dir(folder) {
        for path in entries.flatten().map(|entry| entry.path()) {
            let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        }
    }
    Err(if cloned.status.success() { failed("That repository holds no vault.") } else { git_failed(&cloned) })
}

/// A bare repository's `HEAD` can name a branch nothing was pushed to, so that the clone has no files: takes
/// the branch that holds a vault.
fn check_out_vault(folder: &Path, prompt: bool) -> Result<()> {
    let git = Git::open(folder, prompt)?;
    if git.commit_of("HEAD")?.is_some() {
        return Ok(());
    }
    let listed = git.line(&["for-each-ref", "--format=%(refname:lstrip=3)", "refs/remotes/origin"])?;
    let mut branches: Vec<&str> = listed.lines().collect();
    branches.sort_by_key(|branch| *branch != "main");
    for branch in branches {
        let upstream = format!("refs/remotes/origin/{branch}");
        if git.output(&["cat-file", "-e", &format!("{upstream}:{HEADER}")], None)?.status.success() {
            git.run(&["checkout", "-q", "-B", branch, &upstream])?;
            break;
        }
    }
    Ok(())
}

/// `None` when the vault folder is not a repository.
pub fn status(folder: &Path) -> Result<Option<Status>> {
    git_support().map_err(Error::Unavailable)?;
    if !folder.join(".git").exists() {
        return Ok(None);
    }
    let git = Git::open(folder, false)?;
    let branch = git.branch()?;
    let remote = git.output(&["remote", "get-url", "origin"], None)?;
    let remote = String::from_utf8_lossy(&remote.stdout).trim().to_owned();
    let uncommitted = git.run(&["status", "--porcelain", "-z", "--no-renames"])?;
    let uncommitted = names(&uncommitted).count();
    let upstream = format!("refs/remotes/origin/{branch}");
    let count = |text: &str| text.parse().unwrap_or(0);
    let (ahead, behind) = match (git.commit_of("HEAD")?, git.commit_of(&upstream)?) {
        (Some(_), Some(_)) => {
            let both = git.line(&["rev-list", "--left-right", "--count", &format!("HEAD...{upstream}")])?;
            let (ahead, behind) = both.split_once('\t').unwrap_or_default();
            (count(ahead), count(behind))
        }
        (Some(_), None) => (count(&git.line(&["rev-list", "--count", "HEAD"])?), 0),
        (None, _) => (0, 0),
    };
    Ok(Some(Status { remote, branch, uncommitted, ahead, behind }))
}

/// The newest copy of `vault.json` in the folder, when `vault.json` itself is missing or does not parse, as
/// after a sync service renamed it. [`repair_header`] puts it back.
pub fn missing_header(folder: &Path) -> Option<Header> {
    let text = fs::read_to_string(folder.join(HEADER)).ok();
    if text.is_some_and(|text| Header::parse(&text).is_ok()) {
        return None;
    }
    let found = scan(folder).ok()?;
    header_copies(&found.headers).into_iter().next().map(|(header, _, _)| header)
}

/// Puts back a missing or damaged `vault.json` from the newest copy that opens with the master password.
pub fn repair_header(folder: &Path, password: &str, secret: Option<&RecoverySecret>) -> Result<bool> {
    folder_support().map_err(Error::Unavailable)?;
    if missing_header(folder).is_none() {
        return Ok(false);
    }
    let files = Folder(folder.to_owned());
    let _lock = files.lock()?;
    let access = Access { master: Some((password, secret)), prompt: false };
    let mut problem = None;
    for (header, text, path) in header_copies(&scan(folder)?.headers) {
        match verify(&header, &access) {
            Ok(()) => {
                files.write(HEADER, &text)?;
                remove(&path)?;
                return Ok(true);
            }
            Err(e) => problem = Some(e),
        }
    }
    problem.map_or(Ok(false), Err)
}

fn item_path(id: &Id) -> String {
    format!("items/{id}.pc")
}

/// The item of an item file Passcloud named.
fn item_of(path: &str) -> Option<Id> {
    path.strip_prefix("items/")?.strip_suffix(".pc")?.parse().ok()
}

/// The content and index of an attachment file Passcloud named.
fn chunk_of(path: &str) -> Option<(Id, u32)> {
    let (id, index) = path.strip_prefix("attachments/")?.strip_suffix(".pc")?.split_once('.')?;
    Some((id.parse().ok()?, index.parse().ok()?))
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(unreadable(path, &e)),
        _ => Ok(()),
    }
}

/// What a sync service left in the folder.
#[derive(Default)]
struct Found {
    /// Other versions of item files.
    items: Vec<(Id, PathBuf)>,
    chunks: Vec<(Id, u32, PathBuf)>,
    headers: Vec<PathBuf>,
    waiting: Vec<String>,
}

/// Sync services keep both sides of a conflict by adding to the name, before or after the extension:
/// `x 2.pc` (iCloud), `x (… conflicted copy …).pc` (Dropbox), `x (1).pc` (Drive),
/// `x.sync-conflict-….pc` (Syncthing), and may do so to a folder's name too.
fn added(rest: &str) -> bool {
    rest.chars().next().is_some_and(|c| !c.is_alphanumeric())
}

fn scan(folder: &Path) -> Result<Found> {
    let mut found = Found::default();
    for (name, path) in entries(folder)? {
        if path.is_dir() {
            let Some(kind) = ["items", "attachments"]
                .into_iter()
                .find(|kind| name.strip_prefix(kind).is_some_and(|rest| rest.is_empty() || added(rest)))
            else {
                continue;
            };
            let exact = name == kind;
            for (file, path) in entries(&path)? {
                if let Some(waiting) = arriving(&file) {
                    found.waiting.push(waiting);
                    continue;
                }
                let Some(id) = file.get(..26).and_then(|id| id.parse::<Id>().ok()) else { continue };
                let rest = &file[26..];
                if kind == "items" {
                    if added(rest) && rest.contains(".pc") && !(exact && rest == ".pc") {
                        found.items.push((id, path));
                    }
                } else if let Some(rest) = rest.strip_prefix('.') {
                    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
                    let (index, rest) = rest.split_at(digits);
                    if let Ok(index) = index.parse()
                        && added(rest)
                        && rest.contains(".pc")
                        && !(exact && rest == ".pc")
                    {
                        found.chunks.push((id, index, path));
                    }
                }
            }
        } else if let Some(waiting) = arriving(&name) {
            found.waiting.push(waiting);
        } else if name != HEADER && name.strip_prefix("vault").is_some_and(added) && name.contains(".json") {
            found.headers.push(path);
        }
    }
    Ok(found)
}

fn entries(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| unreadable(dir, &e))? {
        let entry = entry.map_err(|e| unreadable(dir, &e))?;
        if let Ok(name) = entry.file_name().into_string() {
            all.push((name, entry.path()));
        }
    }
    // The same order every run.
    all.sort();
    Ok(all)
}

/// A file a sync service is still fetching: iCloud's placeholder or Syncthing's partial download.
fn arriving(name: &str) -> Option<String> {
    let real = if let Some(name) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
        name
    } else {
        name.strip_prefix(".syncthing.").or_else(|| name.strip_prefix("~syncthing~"))?.strip_suffix(".tmp")?
    };
    (real.contains(".pc") || real.starts_with("vault")).then(|| format!("{real} is still downloading."))
}

/// Merges another version of an item file into the folder's. `false`, changing nothing, when either does not
/// open.
fn take(
    session: &mut Session,
    files: &Folder,
    id: &Id,
    text: &str,
    concurrent: impl FnOnce(&Item, &Item) -> bool,
    report: &mut Report,
) -> Result<bool> {
    let Ok(theirs) = session.open_item_file(id, text) else { return Ok(false) };
    let path = item_path(id);
    let ours = match files.read(&path)? {
        Some(text) => {
            let Ok(ours) = session.open_item_file(id, &text) else { return Ok(false) };
            session.absorb_copy(id.clone(), &text);
            Some(ours)
        }
        None => None,
    };
    session.absorb_copy(id.clone(), text);
    let Some(merged) = session.held(id) else { return Ok(false) };
    if ours.as_ref() != Some(merged) {
        // Theirs as it stands, where that is the result: sealing it again would make it differ for no reason,
        // and devices would keep sending each other the same item.
        if *merged == theirs {
            files.write(&path, text)?;
        } else if let Some(file) = session.item_file(id) {
            files.write(&path, &file.text)?;
        }
        report.changed += 1;
    }
    if let Some(ours) = ours
        && concurrent(&ours, &theirs)
        && let Some(conflict) = clash(&ours, &theirs, merged)
    {
        report.conflicts.push(conflict);
    }
    Ok(true)
}

fn clash(a: &Item, b: &Item, merged: &Item) -> Option<Conflict> {
    if merged.kind != ItemKind::Record || a.updated == b.updated || a.deleted && b.deleted {
        return None;
    }
    let what = match (a.deleted || b.deleted, merged.deleted) {
        (false, _) => Clash::BothEdited,
        (true, true) => Clash::DeletionKept,
        (true, false) => Clash::EditKept,
    };
    let title = [merged, a, b].into_iter().find(|item| !item.deleted)?.title.clone();
    Some(Conflict { id: merged.id.clone(), title, what })
}

fn settle_item(session: &mut Session, files: &Folder, id: &Id, copy: &Path, report: &mut Report) -> Result<()> {
    // Neither side is in the other's history: they were made apart.
    let apart = |a: &Item, b: &Item| {
        let saw = |a: &Item, b: &Item| a.history.iter().any(|revision| revision.updated == b.updated);
        !saw(a, b) && !saw(b, a)
    };
    let text = fs::read_to_string(copy).unwrap_or_default();
    if take(session, files, id, &text, apart, report)? {
        remove(copy)?;
        report.copies += 1;
    } else {
        let name = copy.file_name().unwrap_or_default().to_string_lossy();
        report.wait(format!("{name} is kept beside {id}.pc until both open."));
    }
    Ok(())
}

/// Content never changes once written, so a copy that checks out fills in for a file that is missing or cut.
fn settle_chunks(
    session: &Session,
    files: &Folder,
    copies: Vec<(Id, u32, PathBuf)>,
    report: &mut Report,
) -> Result<()> {
    let used = session.attachment_contents();
    for (id, index, copy) in copies {
        // Nothing refers to it yet, perhaps: leave it.
        let Some(attachment) = used.get(&id) else { continue };
        let text = fs::read_to_string(&copy).unwrap_or_default();
        if !session.check_chunk(attachment, index, &text) {
            let name = copy.file_name().unwrap_or_default().to_string_lossy();
            report.wait(format!("{name} does not check out yet."));
            continue;
        }
        let path = format!("attachments/{id}.{index}.pc");
        if !files.read(&path)?.is_some_and(|held| session.check_chunk(attachment, index, &held)) {
            files.write(&path, &text)?;
        }
        remove(&copy)?;
        report.copies += 1;
    }
    Ok(())
}

/// The copies that are headers, the latest first.
fn header_copies(paths: &[PathBuf]) -> Vec<(Header, String, PathBuf)> {
    let mut all: Vec<_> = paths
        .iter()
        .filter_map(|path| {
            let text = fs::read_to_string(path).ok()?;
            Some((Header::parse(&text).ok()?, text, path.clone()))
        })
        .collect();
    all.sort_by(|a, b| (b.0.revision, &b.1).cmp(&(a.0.revision, &a.1)));
    all
}

fn same_vault(a: &Header, b: &Header) -> bool {
    a.vault_id == b.vault_id && a.profile == b.profile
}

/// Whether a header opens with the master password: a changed one is not accepted without that.
fn verify(header: &Header, access: &Access) -> Result<()> {
    let Some((password, secret)) = access.master else { return Err(Error::NeedsMaster) };
    let keys = Keys::derive(password, secret, &header.setup())?;
    Session::unlock(header.clone(), keys)?;
    Ok(())
}

/// Takes a copy of `vault.json` from a later key change, and removes outdated ones. `true` when one is waiting
/// for the master password.
fn settle_headers(
    session: &Session,
    files: &Folder,
    paths: Vec<PathBuf>,
    access: &Access,
    report: &mut Report,
) -> Result<bool> {
    let current = session.header();
    let copies = header_copies(&paths);
    if copies.len() < paths.len() {
        report.wait("A copy of vault.json does not open yet.".into());
    }
    let (ours, foreign): (Vec<_>, Vec<_>) = copies.into_iter().partition(|(header, _, _)| same_vault(header, current));
    for (_, _, path) in foreign {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        report.wait(format!("{name} belongs to another vault and was left alone."));
    }
    let (newer, outdated): (Vec<_>, Vec<_>) =
        ours.into_iter().partition(|(header, _, _)| header.revision > current.revision);
    for (_, _, path) in outdated {
        remove(&path)?;
        report.copies += 1;
    }
    let Some((header, text, _)) = newer.first() else { return Ok(false) };
    match verify(header, access) {
        Ok(()) => {}
        Err(Error::NeedsMaster) => return Ok(true),
        Err(e) => {
            report.wait(format!("A changed vault.json was not accepted: {e}"));
            return Ok(false);
        }
    }
    files.write(HEADER, text)?;
    report.rekeyed = true;
    for (_, _, path) in newer {
        remove(&path)?;
        report.copies += 1;
    }
    Ok(false)
}

fn note_unreadable(session: &Session, report: &mut Report) {
    for id in session.unreadable() {
        report.wait(format!("items/{id}.pc does not open: it may still be downloading, or is damaged."));
    }
}

/// Refuses addresses that would run a program or put a password in the repository's settings.
fn check_url(url: &str) -> Result<()> {
    if url.is_empty() || url.starts_with('-') || url.contains("::") {
        return Err(failed("That is not a repository address."));
    }
    let lower = url.to_ascii_lowercase();
    let web = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    if web.is_some_and(|rest| rest.split('/').next().is_some_and(|host| host.contains('@'))) {
        return Err(failed(
            "Leave the user, password or token out of the address: Passcloud keeps none. Use git's credential \
             helper, or SSH.",
        ));
    }
    Ok(())
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Whether a path belongs to the vault, however its name is capitalised: those are only ever written after
/// being opened and merged.
fn is_vaults(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let top = path.split('/').next().unwrap_or_default();
    path == HEADER || top == "items" || top == "attachments"
}

/// `git`, unable to run programs that come with a repository or a shared folder.
fn git(prompt: bool) -> Command {
    let mut command = Command::new("git");
    for setting in [
        "core.hooksPath=/dev/null",
        "core.fsmonitor=false",
        "core.symlinks=false",
        "core.autocrlf=false",
        "core.quotePath=false",
        "protocol.ext.allow=never",
    ] {
        command.args(["-c", setting]);
    }
    // Set when Passcloud is run from within another git command, and would point this one elsewhere.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR"] {
        command.env_remove(name);
    }
    command.env("GIT_TERMINAL_PROMPT", if prompt { "1" } else { "0" });
    // A credential helper may be GitHub CLI. Never enable its HTTP debug logging from here.
    command.env_remove("GH_DEBUG");
    // Paths come from the repository: a file named `*` must mean only itself.
    command.env("GIT_LITERAL_PATHSPECS", "1");
    // Commits name no one and nothing.
    for role in ["AUTHOR", "COMMITTER"] {
        command.env(format!("GIT_{role}_NAME"), "Passcloud");
        command.env(format!("GIT_{role}_EMAIL"), "sync@passcloud.invalid");
    }
    command
}

fn run(command: &mut Command, input: Option<&[u8]>) -> Result<Output> {
    let started = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => failed("Git is not installed."),
        _ => failed(format!("Could not run git: {e}")),
    };
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(started)?;
    // Only for commands that read all of it before they write much.
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input).map_err(started)?;
    }
    child.wait_with_output().map_err(started)
}

fn git_failed(output: &Output) -> Error {
    let said = String::from_utf8_lossy(&output.stderr);
    failed(format!("Git could not do it: {}", said.trim()))
}

/// The paths of NUL-separated output.
fn names(output: &[u8]) -> impl Iterator<Item = &str> {
    output.split(|b| *b == 0).filter_map(|name| std::str::from_utf8(name).ok()).filter(|name| !name.is_empty())
}

/// `status, path` pairs of `diff --name-status -z --no-renames`.
fn changes(output: &[u8]) -> Vec<(u8, String)> {
    let mut all = names(output);
    let mut changes = Vec::new();
    while let (Some(status), Some(path)) = (all.next(), all.next()) {
        changes.push((status.as_bytes()[0], path.to_owned()));
    }
    changes
}

/// The repository of a vault folder.
struct Git<'a> {
    folder: &'a Path,
    prompt: bool,
}

impl<'a> Git<'a> {
    fn initialize(folder: &'a Path, branch: &str, prompt: bool) -> Result<Self> {
        let checked = run(git(prompt).args(["check-ref-format", "--branch", branch]), None)?;
        if !checked.status.success() {
            return Err(failed(format!("{branch} is not a branch name.")));
        }
        let made = run(git(prompt).args(["init", "-q", "--"]).arg(folder), None)?;
        if !made.status.success() {
            return Err(git_failed(&made));
        }
        let repository = Self::open(folder, prompt)?;
        repository.run(&["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])?;
        Ok(repository)
    }

    fn open(folder: &'a Path, prompt: bool) -> Result<Self> {
        if !folder.join(".git").exists() {
            return Err(failed("This vault is not in a git repository yet."));
        }
        Ok(Self { folder, prompt })
    }

    fn output(&self, args: &[&str], input: Option<&[u8]>) -> Result<Output> {
        let mut command = git(self.prompt);
        // Named, so git never goes looking for a repository around the folder.
        command.env("GIT_DIR", self.folder.join(".git")).env("GIT_WORK_TREE", self.folder);
        run(command.current_dir(self.folder).args(args), input)
    }

    fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = self.output(args, None)?;
        if output.status.success() { Ok(output.stdout) } else { Err(git_failed(&output)) }
    }

    fn line(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args)?).trim().to_owned())
    }

    /// A command that answers yes or no with its exit code.
    fn check(&self, args: &[&str]) -> Result<bool> {
        let output = self.output(args, None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(git_failed(&output)),
        }
    }

    fn branch(&self) -> Result<String> {
        self.line(&["symbolic-ref", "--short", "HEAD"])
    }

    fn set_github_helper(&self, url: &str, helper: &str) -> Result<()> {
        let key = format!("credential.{url}.helper");
        // The empty entry resets inherited helpers for this URL; nothing is set globally.
        self.run(&["config", "--local", "--replace-all", &key, ""])?;
        self.run(&["config", "--local", "--add", &key, helper])?;
        Ok(())
    }

    fn commit_of(&self, name: &str) -> Result<Option<String>> {
        let output = self.output(&["rev-parse", "-q", "--verify", &format!("{name}^{{commit}}")], None)?;
        Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    }

    fn blob(&self, commit: &str, path: &str) -> Result<String> {
        let bytes = self.run(&["cat-file", "blob", &format!("{commit}:{path}")])?;
        String::from_utf8(bytes).map_err(|_| failed(format!("The repository's {path} is not a vault file.")))
    }

    /// Puts the vault's files in the index, restoring what must not be committed as gone or cut.
    fn stage(&self, session: &mut Session, files: &Folder) -> Result<()> {
        if files.read(".gitignore")?.is_none() {
            files.write(".gitignore", IGNORE)?;
        }
        if self.commit_of("HEAD")?.is_some() {
            let diff =
                self.run(&["diff", "--name-status", "-z", "--no-renames", "HEAD", "--", "items", "attachments"])?;
            let mut used: Option<BTreeMap<Id, Attachment>> = None;
            for (status, path) in changes(&diff) {
                if let Some(id) = item_of(&path) {
                    // A deleted item stays as a file that says so. One that is gone was lost, not deleted.
                    if status == b'D' {
                        let text = self.blob("HEAD", &path)?;
                        session.absorb_copy(id.clone(), &text);
                        match session.item_file(&id) {
                            Some(file) => files.write(&file.path, &file.text)?,
                            None => files.write(&path, &text)?,
                        }
                    }
                } else if let Some((id, index)) = chunk_of(&path)
                    && status != b'A'
                {
                    let used = used.get_or_insert_with(|| referenced(session, files));
                    match used.get(&id) {
                        Some(attachment) => {
                            let held = files.read(&path)?;
                            if !held.is_some_and(|text| session.check_chunk(attachment, index, &text)) {
                                let text = self.blob("HEAD", &path)?;
                                if status == b'D' || session.check_chunk(attachment, index, &text) {
                                    files.write(&path, &text)?;
                                }
                            }
                        }
                        // What no record refers to may go, if every record can say what it refers to.
                        None if status == b'D' && session.unreadable().is_empty() => {
                            self.run(&["rm", "--cached", "-q", "--ignore-unmatch", "--", &path])?;
                        }
                        None => {}
                    }
                }
            }
        }
        let mut paths = vec![".gitignore".to_owned(), HEADER.to_owned()];
        paths.extend(files.item_ids()?.iter().map(item_path));
        paths.extend(
            files.blob_names()?.into_iter().map(|name| format!("attachments/{name}")).filter(|p| chunk_of(p).is_some()),
        );
        let mut list = Vec::new();
        for path in paths {
            list.extend_from_slice(path.as_bytes());
            list.push(0);
        }
        let added = self.output(&["add", "-f", "--pathspec-from-file=-", "--pathspec-file-nul"], Some(&list))?;
        if added.status.success() { Ok(()) } else { Err(git_failed(&added)) }
    }

    /// Commits the index as the next `HEAD`.
    fn commit(&self, parents: &[&str]) -> Result<()> {
        let tree = self.line(&["write-tree"])?;
        let mut args = vec!["commit-tree", &tree, "-m", "Passcloud sync"];
        args.extend(parents.iter().flat_map(|parent| ["-p", parent]));
        let commit = self.line(&args)?;
        self.run(&["update-ref", "HEAD", &commit]).map(drop)
    }

    /// Commits this device's changes, if there are any.
    fn record(&self, session: &mut Session, files: &Folder) -> Result<()> {
        // A file cut short must not replace a good one on the other devices.
        for id in session.unreadable() {
            let path = item_path(id);
            if !self.run(&["status", "--porcelain", "-z", "--", &path])?.is_empty() {
                return Err(failed(format!(
                    "{path} does not open, so nothing was synced. Move it away, or restore it with git."
                )));
            }
        }
        self.stage(session, files)?;
        let head = self.commit_of("HEAD")?;
        match &head {
            Some(head) if !self.check(&["diff", "--cached", "--quiet"])? => self.commit(&[head]),
            Some(_) => Ok(()),
            None => self.commit(&[]),
        }
    }

    /// Takes in the commits of `upstream`: the vault merges its files, and the result is committed. Git never
    /// writes a vault file. Everything is checked before anything is written.
    fn merge(
        &self,
        session: &mut Session,
        files: &Folder,
        upstream: &str,
        access: &Access,
        report: &mut Report,
    ) -> Result<()> {
        let Some(theirs) = self.commit_of(upstream)? else { return Ok(()) };
        if self.check(&["merge-base", "--is-ancestor", &theirs, "HEAD"])? {
            return Ok(());
        }
        let Some(head) = self.commit_of("HEAD")? else { return Ok(()) };
        let base = self.output(&["merge-base", &head, &theirs], None)?;
        let base = if base.status.success() {
            String::from_utf8_lossy(&base.stdout).trim().to_owned()
        } else {
            // Two histories that started apart: against nothing.
            let empty = self.output(&["mktree"], Some(b""))?;
            String::from_utf8_lossy(&empty.stdout).trim().to_owned()
        };
        let holds = |commit: &str| {
            let object = format!("{commit}:{HEADER}");
            self.output(&["cat-file", "-e", &object], None).map(|output| output.status.success())
        };
        let their_header = if holds(&theirs)? {
            let text = self.blob(&theirs, HEADER)?;
            let header = Header::parse(&text)?;
            if !same_vault(&header, session.header()) {
                return Err(failed("The repository holds another vault. Nothing was changed."));
            }
            Some((header, text))
        } else {
            // A new repository with a README, or one whose `vault.json` was deleted, which this device puts
            // back. Items without it that this vault never had are someone else's.
            if !holds(&base)? && !self.run(&["ls-tree", "--name-only", &theirs, "--", "items"])?.is_empty() {
                return Err(failed("The repository holds no vault. Nothing was changed."));
            }
            None
        };
        let diff = |to: &str| self.run(&["diff", "--name-status", "-z", "--no-renames", &base, to]);
        let incoming = changes(&diff(&theirs)?);
        let ours: BTreeSet<String> = changes(&diff(&head)?).into_iter().map(|(_, path)| path).collect();

        let mut items = Vec::new();
        for (status, path) in &incoming {
            if let Some(id) = item_of(path)
                && *status != b'D'
            {
                let text = self.blob(&theirs, path)?;
                if session.open_item_file(&id, &text).is_err() {
                    return Err(failed(format!(
                        "The repository's {path} does not open: it may be from a newer version of Passcloud. \
                         Nothing was changed."
                    )));
                }
                items.push((id, path, text));
            }
        }
        // Every device picks the same of two headers, so that they stop changing it back.
        let held = files.read(HEADER)?.unwrap_or_default();
        let new_header = their_header.filter(|(header, text)| {
            *text != held
                && incoming.iter().any(|(_, path)| path == HEADER)
                && (header.revision, text) > (session.header().revision, &held)
        });
        if let Some((header, _)) = &new_header {
            verify(header, access)?;
        }

        let _lock = files.lock()?;
        for (id, path, text) in items {
            if !take(session, files, &id, &text, |_, _| ours.contains(path.as_str()), report)? {
                // Ours does not open and is committed already, so git keeps it. Theirs opens.
                files.write(path, &text)?;
                session.absorb(id, &text)?;
                report.changed += 1;
            }
        }
        // Before removing content, look again at every record: another program may just have saved one.
        let removing = incoming.iter().any(|(status, path)| *status == b'D' && chunk_of(path).is_some());
        let used = if removing { referenced(session, files) } else { session.attachment_contents() };
        for (status, path) in &incoming {
            if let Some((id, index)) = chunk_of(path) {
                let attachment = used.get(&id);
                if *status == b'D' {
                    if attachment.is_none() && session.unreadable().is_empty() {
                        files.remove(path)?;
                    }
                    continue;
                }
                let good = files.read(path)?.is_some_and(|text| {
                    attachment.is_none_or(|attachment| session.check_chunk(attachment, index, &text))
                });
                if !good {
                    files.write(path, &self.blob(&theirs, path)?)?;
                }
            } else if !is_vaults(path) && !ours.contains(path) {
                // Something else kept in the repository, such as a README.
                if *status == b'D' {
                    self.run(&["rm", "-q", "-f", "--ignore-unmatch", "--", path])?;
                } else {
                    self.run(&["checkout", "-q", &theirs, "--", path])?;
                }
            }
        }
        // A record may have come to refer to content this device removed and the repository still has.
        if !used.is_empty() {
            let held: BTreeSet<String> = files.blob_names()?.into_iter().collect();
            let listed = self.run(&["ls-tree", "-r", "-z", "--name-only", &theirs, "--", "attachments"])?;
            for path in names(&listed) {
                if let Some((id, _)) = chunk_of(path)
                    && used.contains_key(&id)
                    && !path.strip_prefix("attachments/").is_some_and(|name| held.contains(name))
                {
                    files.write(path, &self.blob(&theirs, path)?)?;
                }
            }
        }
        if let Some((_, text)) = new_header {
            files.write(HEADER, &text)?;
            report.rekeyed = true;
        }

        self.stage(session, files)?;
        let tree = self.line(&["write-tree"])?;
        if tree == self.line(&["rev-parse", &format!("{theirs}^{{tree}}")])? {
            self.run(&["update-ref", "HEAD", &theirs]).map(drop)?;
        } else {
            self.commit(&[&head, &theirs])?;
        }
        Ok(())
    }
}

/// What the records refer to, the folder's latest included.
fn referenced(session: &mut Session, files: &Folder) -> BTreeMap<Id, Attachment> {
    for id in files.item_ids().unwrap_or_default() {
        if let Ok(Some(text)) = files.read(&item_path(&id)) {
            session.absorb_copy(id, &text);
        }
    }
    session.attachment_contents()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "ios")))]
    #[test]
    fn github_helper_only_handles_the_created_repository() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let repo = Git::initialize(dir.path(), "main", false).unwrap();
        let gh = dir.path().join("GitHub's CLI");
        fs::write(&gh, "#!/bin/sh\nprintf 'username=local\\npassword=test\\n'\n").unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
        let created = "https://github.com/alice/vault.git";
        let other = "https://github.com/alice/other.git";
        repo.set_github_helper(created, &github_git_helper(&gh).unwrap()).unwrap();

        let global = dir.path().join("global-config");
        fs::write(
            &global,
            "[credential]\n\thelper = \"!f() { printf 'username=global\\\\npassword=test\\\\n'; }; f\"\n",
        )
        .unwrap();
        for (url, expected) in [(created, "local"), (other, "global")] {
            let output = run(
                git(false)
                    .current_dir(dir.path())
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", &global)
                    .args(["credential", "fill"]),
                Some(format!("url={url}\n\n").as_bytes()),
            )
            .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let credentials = String::from_utf8_lossy(&output.stdout);
            assert!(credentials.lines().any(|line| line.strip_prefix("username=") == Some(expected)));
        }
    }

    #[test]
    fn addresses_that_run_programs_or_hold_passwords_are_refused() {
        for bad in ["", "-oProxyCommand=x", "ext::sh -c id", "https://token@github.com/a/b", "HTTPS://a:b@host/x"] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        for good in ["git@github.com:a/b.git", "ssh://git@host/x", "https://github.com/a/b", "/srv/vault.git"] {
            assert!(check_url(good).is_ok(), "{good}");
        }
    }
}
