//! Runs the real program in a pseudo-terminal. What it draws is covered by the snapshots in `src/tui`.
#![cfg(unix)]

use std::{error::Error, process::Command};

use rexpect::session::{PtySession, spawn_command};

const MASTER: &str = "correct horse battery staple";

fn start(dir: &std::path::Path, args: &[&str]) -> Result<PtySession, rexpect::error::Error> {
    // A new pseudo-terminal has no size, and then there is nothing to draw on.
    let mut command = Command::new("sh");
    command.args(["-c", "stty rows 40 cols 120 && exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_passcloud")]);
    command.arg("--vault-dir").arg(dir).args(args).env("TERM", "xterm-256color").env_remove("NO_COLOR");
    spawn_command(command, Some(10_000))
}

#[test]
fn unlocks_finds_and_quits() -> Result<(), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    // Asked for at the terminal, twice, because the vault is new.
    let mut p = start(tmp.path(), &["save", "github.com", "spencer"])?;
    p.exp_string("Master password: ")?;
    p.send_line(MASTER)?;
    p.exp_string("Type it again: ")?;
    p.send_line(MASTER)?;
    let shown = p.exp_string("Saved github.com (spencer).")?;
    assert!(shown.contains("maroon outsmart") && !shown.contains("horse"));

    let mut p = start(tmp.path(), &[])?;
    p.exp_string("\x1b[?1049h")?;
    p.exp_string("Unlock")?;
    p.send(&format!("{MASTER}\r"))?;
    p.flush()?;
    let shown = p.exp_string("maroon")?;
    assert!(!shown.contains("horse"));
    p.send("git\x0f")?;
    p.flush()?;
    // The first character of the password is a symbol, drawn on its own.
    p.exp_string("7")?;
    p.send_control('c')?;
    p.exp_string("\x1b[?1049l")?;
    p.exp_eof()?;
    Ok(())
}
