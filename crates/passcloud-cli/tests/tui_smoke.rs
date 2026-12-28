//! Runs the real program in a pseudo-terminal. What it draws is covered by the snapshots in `src/tui`.
#![cfg(unix)]

use std::{error::Error, process::Command};

use rexpect::session::{PtySession, spawn_command};

const MASTER: &str = "correct horse battery staple";

fn start(dir: &std::path::Path, args: &[&str]) -> Result<PtySession, rexpect::error::Error> {
    // A new pseudo-terminal has no size, and then there is nothing to draw on.
    let mut command = Command::new("sh");
    command.args(["-c", "stty rows 40 cols 120 && exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_passcloud")]);
    command.arg("--vault-dir").arg(dir.join("vault")).args(args).env("TERM", "xterm-256color").env_remove("NO_COLOR");
    // Never the real keychain or the real user data.
    command.env("PASSCLOUD_NO_KEYCHAIN", "1").env("PASSCLOUD_STATE_DIR", dir.join("state"));
    // The app lists the other vaults of the user's data folder, on the lock screen too.
    command.env("HOME", dir).env("XDG_DATA_HOME", dir.join("data"));
    spawn_command(command, Some(10_000))
}

#[test]
fn unlocks_finds_and_quits() -> Result<(), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    // Asked for at the terminal, twice, because the vault is new.
    let mut p = start(tmp.path(), &["init", "--from", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profile.json")])?;
    p.exp_string("Master password: ")?;
    p.send_line(MASTER)?;
    p.exp_string("Type it again: ")?;
    p.send_line(MASTER)?;
    let shown = p.exp_string("Keep your profile")?;
    assert!(shown.contains("Made a vault") && !shown.contains("horse"));

    let mut p = start(tmp.path(), &["save", "github.com", "spencer"])?;
    p.exp_string("Master password: ")?;
    p.send_line(MASTER)?;
    p.exp_string("Saved github.com (spencer).")?;

    let mut p = start(tmp.path(), &[])?;
    p.exp_string("\x1b[?1049h")?;
    p.exp_string("Unlock")?;
    p.send(&format!("{MASTER}\r"))?;
    p.flush()?;
    let shown = p.exp_string("Unlocked")?;
    assert!(!shown.contains("horse"));
    p.send("git\x0f")?;
    p.flush()?;
    p.exp_string("hide")?;
    p.send_control('c')?;
    p.exp_string("\x1b[?1049l")?;
    p.exp_eof()?;
    Ok(())
}
