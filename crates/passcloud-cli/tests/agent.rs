//! The SSH agent, driven by OpenSSH's own tools.
#![cfg(unix)]

mod common;

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use common::{MASTER, Vault, script};

fn tool(name: &str) -> bool {
    let found = Command::new(name).arg("-?").output().is_ok();
    if !found {
        eprintln!("Skipped: {name} is not installed.");
    }
    found
}

/// A key made by ssh-keygen and saved in the vault.
fn key(vault: &Vault, name: &str, kind: &[&str], passphrase: &str) -> PathBuf {
    let path = vault.path(name);
    let made = Command::new("ssh-keygen")
        .args(["-q", "-C", name, "-N", passphrase, "-f"])
        .arg(&path)
        .args(kind)
        .status()
        .unwrap();
    assert!(made.success());
    let mut args = vec!["add", "--template", "ssh-key", "--title", name];
    let file = format!("private-key={}", path.display());
    args.extend(["--set-file", &file]);
    if !passphrase.is_empty() {
        args.extend(["--set", "passphrase"]);
    }
    vault.typed(&format!("{passphrase}\n"), &args);
    // The private key has to come from the agent from here on.
    fs::remove_file(&path).unwrap();
    path.with_extension("pub")
}

struct Agent {
    child: Child,
    socket: PathBuf,
}

impl Agent {
    fn start(vault: &Vault, args: &[&str], envs: &[(&str, &Path)]) -> Self {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_passcloud"));
        command
            .env("PASSCLOUD_NO_KEYCHAIN", "1")
            .env("PASSCLOUD_STATE_DIR", vault.path("state"))
            .env_remove("SSH_ASKPASS")
            .arg("--vault-dir")
            .arg(vault.dir())
            .args(["--master-stdin", "ssh-agent"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            command.env(name, value);
        }
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(MASTER.as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let socket = line.strip_prefix("SSH_AUTH_SOCK='").and_then(|l| l.split_once('\'')).map(|l| l.0);
        let Some(socket) = socket else {
            let mut error = String::new();
            child.stderr.take().unwrap().read_to_string(&mut error).unwrap();
            panic!("the agent did not start: {line}{error}");
        };
        let socket = PathBuf::from(socket);
        Self { child, socket }
    }

    fn client(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.env("SSH_AUTH_SOCK", &self.socket);
        command
    }

    fn list(&self) -> String {
        String::from_utf8(self.client("ssh-add").arg("-l").output().unwrap().stdout).unwrap()
    }

    /// Signs a file with a key that only the agent holds, and has ssh-keygen check the signature.
    fn signs(&self, vault: &Vault, public: &Path) -> bool {
        let message = vault.file("message", "signed by the agent\n");
        let _ = fs::remove_file(format!("{message}.sig"));
        let signed = self
            .client("ssh-keygen")
            .args(["-Y", "sign", "-n", "file", "-f"])
            .arg(public)
            .arg(&message)
            .output()
            .unwrap();
        if !signed.status.success() {
            return false;
        }
        let checked = Command::new("ssh-keygen")
            .args(["-Y", "check-novalidate", "-n", "file", "-s", &format!("{message}.sig")])
            .stdin(fs::File::open(&message).unwrap())
            .output()
            .unwrap();
        assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));
        true
    }

    fn stopped(&mut self) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn lists_and_signs_with_the_vaults_keys() {
    if !tool("ssh-add") || !tool("ssh-keygen") {
        return;
    }
    let vault = Vault::new();
    let keys = [
        key(&vault, "ed", &["-t", "ed25519"], ""),
        key(&vault, "curve", &["-t", "ecdsa", "-b", "256"], ""),
        key(&vault, "rsa", &["-t", "rsa", "-b", "2048"], ""),
        key(&vault, "locked", &["-t", "ed25519"], "open sesame"),
    ];
    let socket = vault.path("agent.sock");
    let mut agent = Agent::start(&vault, &["--socket", socket.to_str().unwrap()], &[]);
    assert_eq!(agent.socket, socket);
    assert_eq!(fs::metadata(&socket).unwrap().permissions().mode() & 0o777, 0o600);

    let listed = agent.list();
    assert_eq!(listed.lines().count(), 4, "{listed}");
    for (name, public) in ["ed", "curve", "rsa", "locked"].into_iter().zip(&keys) {
        assert!(listed.contains(name), "{listed}");
        assert!(agent.signs(&vault, public), "{name}");
    }

    // Keys cannot be removed, and nothing is added.
    assert!(!agent.client("ssh-add").arg("-D").output().unwrap().status.success());
    assert_eq!(agent.list().lines().count(), 4);

    // A second agent does not take the socket over.
    let taken = vault.run(&["ssh-agent", "--socket", socket.to_str().unwrap()]);
    assert!(taken.code == 1 && taken.err.contains("already listening"), "{}", taken.err);

    Command::new("kill").arg(agent.child.id().to_string()).status().unwrap();
    assert!(agent.stopped() && !socket.exists());
}

#[test]
fn asks_before_signing_when_told_to() {
    if !tool("ssh-keygen") {
        return;
    }
    let vault = Vault::new();
    let public = key(&vault, "ed", &["-t", "ed25519"], "");
    let (ask, answer, asked) = (vault.path("ask"), vault.path("answer"), vault.path("asked"));
    script(&ask, &format!("echo \"$1\" >> '{}'\nexit \"$(cat '{}')\"", asked.display(), answer.display()));
    let agent = Agent::start(&vault, &["--confirm"], &[("SSH_ASKPASS", &ask)]);
    fs::write(&answer, "1").unwrap();
    assert!(!agent.signs(&vault, &public));
    fs::write(&answer, "0").unwrap();
    assert!(agent.signs(&vault, &public));
    let questions = fs::read_to_string(asked).unwrap();
    assert!(questions.lines().count() >= 2 && questions.contains("ed (SHA256:"), "{questions}");
}

#[test]
fn locks_when_idle() {
    let vault = Vault::new();
    if !tool("ssh-keygen") {
        return;
    }
    key(&vault, "ed", &["-t", "ed25519"], "");
    let mut agent = Agent::start(&vault, &["--idle", "1s"], &[]);
    let folder = agent.socket.parent().unwrap().to_owned();
    assert_eq!(fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(agent.stopped() && !folder.exists());
}

#[test]
fn needs_a_key_to_serve() {
    let vault = Vault::new();
    assert!(vault.refused(&["ssh-agent"]).contains("no SSH key"));
}
