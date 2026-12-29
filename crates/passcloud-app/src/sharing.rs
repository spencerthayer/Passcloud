//! Setting up and running sync, and saying what it did. The work itself is in [`crate::sync`].

use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

use passcloud_core::{RecoverySecret, SecurityMode};
use zeroize::Zeroizing;

use crate::{
    App,
    dialogs::Dialog,
    pick::{Pick, Purpose},
    sync::{self, Access, Direction, Error, Report},
};

/// Sync work waiting to be run, which takes a while: an app paints that it is busy, then derives.
pub(crate) enum Job {
    Sync(Direction),
    Settle,
    Connect { url: String, branch: String },
    CreateGithub { name: String },
    Clone { url: String, vault: String },
}

/// The master password, typed to take keys that another device changed.
pub(crate) type Master = (Zeroizing<String>, Option<RecoverySecret>);

pub(crate) const GITHUB_DEVICE_URL: &str = "https://github.com/login/device";

/// `gh` owns the sign-in and credentials. Passcloud keeps only the device code while the dialog is open.
pub(crate) struct GithubLogin {
    child: Child,
    code: Receiver<String>,
}

enum LoginUpdate {
    Code(String),
    Finished(Result<(), Error>),
}

impl GithubLogin {
    fn start() -> Result<Self, Error> {
        let program = sync::github_cli()?;
        let child = sync::github_command(&program)
            .args([
                "auth",
                "login",
                "--web",
                "--hostname",
                "github.com",
                "--git-protocol",
                "https",
                "--clipboard=false",
            ])
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Failed(format!("Could not start GitHub CLI: {e}")))?;
        let (send, code) = mpsc::channel();
        let mut login = Self { child, code };
        let stderr = login.child.stderr.take().expect("piped GitHub CLI stderr");
        thread::Builder::new()
            .spawn(move || {
                let mut stderr = BufReader::new(stderr);
                let mut line = Vec::new();
                while stderr.read_until(b'\n', &mut line).is_ok_and(|n| n != 0) {
                    if let Some(code) = std::str::from_utf8(&line).ok().and_then(github_code) {
                        let _ = send.send(code.into());
                        break;
                    }
                    line.clear();
                }
                // Discard all remaining output, so it cannot block gh or appear in Passcloud.
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            })
            .map_err(|e| Error::Failed(format!("Could not read the GitHub sign-in code: {e}")))?;
        Ok(login)
    }

    fn poll(&mut self) -> Option<LoginUpdate> {
        match self.child.try_wait() {
            Ok(None) => self.code.try_recv().ok().map(LoginUpdate::Code),
            Ok(Some(status)) if status.success() => Some(LoginUpdate::Finished(Ok(()))),
            Ok(Some(_)) => Some(LoginUpdate::Finished(Err(Error::Failed(
                "GitHub CLI could not finish signing in. Use the latest GitHub CLI from https://cli.github.com/ \
                 and try again with a fresh code. If Passcloud was launched with GH_TOKEN or GITHUB_TOKEN set, \
                 GitHub CLI uses that credential instead of browser sign-in."
                    .into(),
            )))),
            Err(e) => Some(LoginUpdate::Finished(Err(Error::Failed(format!("Could not wait for GitHub CLI: {e}"))))),
        }
    }
}

impl Drop for GithubLogin {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn github_code(line: &str) -> Option<&str> {
    let code = line.trim().strip_prefix("! First copy your one-time code: ")?;
    let (first, second) = code.split_once('-')?;
    (first.len() == 4
        && second.len() == 4
        && first.bytes().chain(second.bytes()).all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
    .then_some(code)
}

impl App {
    /// The folder of the vault on screen, where it is one.
    fn vault_folder(&self) -> Option<PathBuf> {
        sync::folder_support().is_ok().then(|| PathBuf::from(self.dir.location())).filter(|folder| folder.is_dir())
    }

    /// What the sync list says about this vault.
    fn sync_note(&self) -> String {
        if let Err(why) = sync::folder_support() {
            return why.into();
        }
        let Some(folder) = self.vault_folder() else { return "This vault is not kept in a folder.".into() };
        let at = format!("The vault is in {}.", folder.display());
        if let Err(why) = sync::git_support() {
            return format!("{at} {why}");
        }
        match sync::status(&folder) {
            Ok(None) => format!(
                "{at} A folder that iCloud, Dropbox or Syncthing keeps in step needs nothing more; or create or \
                 connect a git repository."
            ),
            Ok(Some(s)) => {
                let remote = if s.remote.is_empty() { "no repository" } else { &s.remote };
                format!(
                    "git, branch {}, with {remote}. {} changed here, {} to send, {} to take in.",
                    s.branch, s.uncommitted, s.ahead, s.behind
                )
            }
            Err(e) => e.to_string(),
        }
    }

    pub(crate) fn open_sync(&mut self) {
        let folder = self.vault_folder();
        let git = folder.is_some() && sync::git_support().is_ok();
        let repository = folder.as_deref().is_some_and(sync::is_git);
        let can_clone = sync::git_support().is_ok() && self.device.folder("new").is_some();
        let note = self.sync_note();
        self.dialog =
            Some(Dialog::Pick(Pick::new(Purpose::Sync { note, folder: folder.is_some(), git, repository, can_clone })));
    }

    pub(crate) fn start_github_login(&mut self) {
        self.close_dialogs();
        match GithubLogin::start() {
            Ok(login) => {
                self.github_login = Some(login);
                self.dialog = Some(Dialog::github_waiting());
            }
            Err(e) => self.dialog = Some(Dialog::notice("GitHub sign-in did not start", e.to_string())),
        }
    }

    /// Returns true when a sign-in dialog changed and needs painting.
    pub(crate) fn poll_github_login(&mut self) -> bool {
        match self.github_login.as_mut().and_then(GithubLogin::poll) {
            None => false,
            Some(LoginUpdate::Code(code)) => {
                self.dialog = Some(Dialog::github_device(code));
                true
            }
            Some(LoginUpdate::Finished(result)) => {
                self.github_login = None;
                self.dialog = Some(match result {
                    Ok(()) => Dialog::notice(
                        "Signed in to GitHub",
                        "Return to Sync to create a private GitHub repository or resume syncing.".into(),
                    ),
                    Err(e) => Dialog::notice("GitHub sign-in did not finish", e.to_string()),
                });
                true
            }
        }
    }

    /// Runs a job once the screen says it is busy.
    pub(crate) fn queue(&mut self, job: Job) {
        self.close_dialogs();
        self.say("Syncing…");
        self.job = Some((job, None));
    }

    pub(crate) fn run_job(&mut self, job: Job, master: Option<Master>) {
        let (job, created) = match job {
            Job::CreateGithub { name } => {
                let result = self
                    .vault_folder()
                    .filter(|_| self.session.is_some())
                    .ok_or_else(|| {
                        Error::Failed("Unlock a vault kept in a folder before creating a repository.".into())
                    })
                    .and_then(|folder| sync::create_github_repository(&folder, &name));
                match result {
                    Ok(url) => (Job::Sync(Direction::Both), Some(url)),
                    Err(e) => {
                        self.dialog = Some(Dialog::notice("Repository setup did not finish", e.to_string()));
                        return;
                    }
                }
            }
            job => (job, None),
        };
        let done = match &job {
            Job::Clone { url, vault } => self.clone_vault(url, vault),
            _ => self.run_sync(&job, master.as_ref()),
        };
        match done {
            Ok(()) => {}
            Err(Error::NeedsMaster) if master.is_none() => {
                let needs_secret = self.session.as_ref().is_some_and(|session| {
                    let profile = &session.header().profile;
                    profile.security_mode == SecurityMode::HighSecurity
                        && self.keeper.load(&profile.profile_id).is_none()
                });
                self.dialog = Some(Dialog::sync_master(job, needs_secret));
            }
            Err(e) => {
                let message = match created {
                    Some(url) => format!(
                        "Created {url}, but the first sync did not finish. Check your network and GitHub sign-in, \
                         then choose Sync now.\n\n{e}"
                    ),
                    _ => e.to_string(),
                };
                self.dialog = Some(Dialog::notice("Sync did not finish", message));
            }
        }
    }

    fn run_sync(&mut self, job: &Job, master: Option<&Master>) -> Result<(), Error> {
        let folder = self.vault_folder().ok_or_else(|| Error::Failed("This vault is not kept in a folder.".into()))?;
        let kept = master.and_then(|(_, typed)| {
            let profile = &self.session.as_ref()?.header().profile.profile_id;
            typed.is_none().then(|| self.keeper.load(profile)).flatten()
        });
        let access = Access {
            master: master.map(|(password, typed)| (password.as_str(), typed.as_ref().or(kept.as_ref()))),
            prompt: false,
        };
        let session = self.session.as_mut().ok_or_else(|| Error::Failed("Locked.".into()))?;
        let report = match job {
            Job::Sync(direction) => sync::sync(&self.dir, session, &folder, &access, *direction)?,
            Job::Settle => sync::settle(&self.dir, session, &folder, &access)?,
            Job::Connect { url, branch } => sync::connect(&self.dir, session, &folder, url, branch, &access)?,
            Job::Clone { .. } | Job::CreateGithub { .. } => unreachable!("handled by run_job"),
        };
        self.took_in(&report);
        if !report.rekeyed {
            self.dialog = Some(Dialog::notice("Synced", report.lines().join("\n")));
        }
        Ok(())
    }

    /// Shows what changed, and locks if the keys did.
    fn took_in(&mut self, report: &Report) {
        self.forget_files();
        if report.rekeyed {
            self.lock_now();
            self.lock.problem = Some("The vault's keys were changed on another device. Unlock again.".into());
        } else {
            self.read_at = self.dir.stamp();
            self.search_changed();
        }
    }

    /// Merges what a sync service left in the vault folder, saying only what matters.
    pub(crate) fn settle_folder(&mut self) {
        let Some(folder) = self.vault_folder() else { return };
        let Some(session) = &mut self.session else { return };
        match sync::settle(&self.dir, session, &folder, &Access::default()) {
            Ok(report) if report.copies > 0 || !report.conflicts.is_empty() => {
                self.took_in(&report);
                if self.session.is_some() && self.dialog.is_none() {
                    self.dialog = Some(Dialog::notice("Merged another device's changes", report.lines().join("\n")));
                }
            }
            Ok(_) => {}
            Err(e) => self.complain(e.to_string()),
        }
    }

    /// Makes a new vault folder from a repository, and goes to its lock screen.
    fn clone_vault(&mut self, url: &str, vault: &str) -> Result<(), Error> {
        let folder = self.device.folder(vault).ok_or_else(|| Error::Failed("There is nowhere to put it.".into()))?;
        sync::clone(url, &folder, false)?;
        self.refresh_vaults();
        self.switch_vault(vault);
        self.say(format!("Cloned {vault}. Unlock it with its master password."));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::github_code;

    #[test]
    fn accepts_only_the_github_cli_device_code_line() {
        assert_eq!(github_code("! First copy your one-time code: W7X8-Y9Z1\r\n"), Some("W7X8-Y9Z1"));
        for line in [
            "W7X8-Y9Z1",
            "Open this URL to continue in your web browser: https://example.com/W7X8-Y9Z1",
            "! First copy your one-time code: W7X8-Y9Z1 EXTRA",
            "! First copy your one-time code: W7X8-Y9z1",
            "! First copy your one-time code: W7X8-Y9Z12",
            "! First copy your one-time code: W7X8–Y9Z1",
        ] {
            assert_eq!(github_code(line), None);
        }
    }
}
