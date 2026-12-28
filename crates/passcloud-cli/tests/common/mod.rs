//! A vault in a temporary folder, driven through the real program.
#![allow(dead_code)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use assert_cmd::Command;

pub const MASTER: &str = "correct horse battery staple\n";
/// A fixed profile, so that the passwords are the same every run.
pub const PROFILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profile.json");

pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}

pub struct Vault {
    tmp: tempfile::TempDir,
}

impl Vault {
    pub fn new() -> Self {
        let vault = Self { tmp: tempfile::tempdir().unwrap() };
        vault.ok(&["init", "--from", PROFILE]);
        vault
    }

    pub fn dir(&self) -> PathBuf {
        self.tmp.path().join("vault")
    }

    /// A file beside the vault.
    pub fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    pub fn file(&self, name: &str, text: &str) -> String {
        fs::write(self.path(name), text).unwrap();
        self.path(name).to_str().unwrap().to_owned()
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::cargo_bin("passcloud").unwrap();
        command
            // Never the real keychain or the real user data.
            .env("PASSCLOUD_NO_KEYCHAIN", "1")
            .env("PASSCLOUD_STATE_DIR", self.tmp.path().join("state"))
            .arg("--vault-dir")
            .arg(self.dir())
            .arg("--master-stdin")
            .args(args);
        command
    }

    /// Runs with these lines after the master password.
    pub fn with(&self, lines: &str, args: &[&str]) -> Ran {
        finish(self.command(args).write_stdin(format!("{MASTER}{lines}")))
    }

    pub fn run(&self, args: &[&str]) -> Ran {
        self.with("", args)
    }

    /// Runs a command that has to work, and returns what it printed.
    pub fn ok(&self, args: &[&str]) -> String {
        self.typed("", args)
    }

    pub fn typed(&self, lines: &str, args: &[&str]) -> String {
        let ran = self.with(lines, args);
        assert_eq!(ran.code, 0, "{args:?}: {}", ran.err);
        ran.out
    }

    /// The error of a command that has to fail, having printed nothing.
    pub fn refused(&self, args: &[&str]) -> String {
        let ran = self.run(args);
        assert_eq!((ran.code, ran.out.as_str()), (1, ""), "{args:?}: {}", ran.err);
        ran.err
    }

    /// One field of a record, as `get` prints it.
    pub fn field(&self, record: &str, field: &str) -> String {
        self.ok(&["get", record, "--field", field, "--print"]).trim_end_matches('\n').to_owned()
    }
}

pub fn finish(command: &mut Command) -> Ran {
    let output = command.output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    Ran { code: output.status.code().unwrap_or(-1), out: text(output.stdout), err: text(output.stderr) }
}

/// A script that stands in for another program.
#[cfg(unix)]
pub fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
