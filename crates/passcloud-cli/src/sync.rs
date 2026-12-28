//! `passcloud sync`: a vault folder kept in step through a sync service or git.

use std::{
    io::{self, IsTerminal},
    path::Path,
};

use passcloud_app::sync::{self, Access, Direction, Report};
use passcloud_core::{Session, VaultStore};

use crate::{
    Outcome,
    args::SyncAction,
    commands::print,
    master::{Secrets, Typed},
};

/// Whether git may ask for a password: only when someone is there to type it.
fn prompt(secrets: &Secrets) -> bool {
    !secrets.stdin && io::stdin().is_terminal()
}

/// Needs no unlocked vault.
pub fn clone(folder: &Path, url: &str, secrets: &Secrets) -> Outcome {
    sync::clone(url, folder, prompt(secrets))?;
    eprintln!("Cloned into {}. It opens with that vault's master password.", folder.display());
    Ok(())
}

/// Needs no unlocked vault.
pub fn status(folder: &Path) -> Outcome {
    let Some(status) = sync::status(folder)? else {
        return print("Not a git repository. `passcloud sync init <url>` makes it one.\n");
    };
    let remote = if status.remote.is_empty() { "none" } else { &status.remote };
    print(&format!(
        "Repository: {remote}\nBranch: {}\nNot committed: {}\nTo send: {}\nTo take in: {} (as of the last fetch)\n",
        status.branch, status.uncommitted, status.ahead, status.behind
    ))
}

/// Everything that changes the vault.
pub fn run(
    dir: &VaultStore,
    folder: &Path,
    (mut session, typed): (Session, Typed),
    secrets: &Secrets,
    action: Option<SyncAction>,
) -> Outcome {
    let access = Access { master: Some((&typed.master, typed.recovery.as_ref())), prompt: prompt(secrets) };
    let report = match action {
        None if sync::is_git(folder) => sync::sync(dir, &mut session, folder, &access, Direction::Both)?,
        None => {
            let mut report = sync::settle(dir, &mut session, folder, &access)?;
            report.check_attachments(&session);
            report
        }
        Some(SyncAction::Init { url, branch }) => {
            eprintln!("The repository keeps every earlier version, encrypted. All open with this master password.");
            sync::connect(dir, &mut session, folder, &url, &branch, &access)?
        }
        Some(SyncAction::Pull) => sync::sync(dir, &mut session, folder, &access, Direction::Pull)?,
        Some(SyncAction::Push) => sync::sync(dir, &mut session, folder, &access, Direction::Push)?,
        Some(SyncAction::Status | SyncAction::Clone { .. }) => unreachable!("handled without unlocking"),
    };
    tell(report)
}

fn tell(mut report: Report) -> Outcome {
    // Every command unlocks anew here, so there is nothing to lock.
    if std::mem::take(&mut report.rekeyed) {
        eprintln!("The vault's keys were changed on another device. This one has taken the change.");
    }
    let mut text = report.lines().join("\n");
    text.push('\n');
    print(&text)
}
