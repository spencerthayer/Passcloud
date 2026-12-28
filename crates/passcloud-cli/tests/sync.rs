//! `passcloud attach` and `passcloud sync`, between two computers and a bare repository.

use std::{fs, path::Path, process};

use assert_cmd::Command;

const MASTER: &str = "correct horse battery staple\n";
const PROFILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profile.json");

fn passcloud(dir: &Path, args: &[&str]) -> process::Output {
    Command::cargo_bin("passcloud")
        .unwrap()
        // Never the real keychain or the real user data.
        .env("PASSCLOUD_NO_KEYCHAIN", "1")
        .env("PASSCLOUD_STATE_DIR", dir.with_extension("state"))
        .arg("--vault-dir")
        .arg(dir)
        .arg("--master-stdin")
        .args(args)
        .write_stdin(MASTER)
        .output()
        .unwrap()
}

/// Runs a command that has to work, and returns what it printed.
fn ok(dir: &Path, args: &[&str]) -> String {
    let output = passcloud(dir, args);
    assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn files_are_attached_listed_written_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("vault");
    ok(&dir, &["init", "--from", PROFILE]);
    ok(&dir, &["add", "--template", "document", "--title", "Passport"]);
    let scan = tmp.path().join("scan.pdf");
    fs::write(&scan, b"the first scan").unwrap();
    let scan = scan.to_str().unwrap();

    // The template's field for one file takes the first; another goes in a field of its own.
    ok(&dir, &["attach", "add", "Passport", scan]);
    let other = tmp.path().join("photo.png");
    fs::write(&other, b"a photo").unwrap();
    ok(&dir, &["attach", "add", "Passport", other.to_str().unwrap()]);
    let list = ok(&dir, &["attach", "list", "Passport", "--json"]);
    let list: serde_json::Value = serde_json::from_str(&list).unwrap();
    let mut files: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap(), f["field"].as_str().unwrap(), f["type"].as_str().unwrap()))
        .collect();
    files.sort_unstable();
    assert_eq!(files, [("photo.png", "attachments", "image/png"), ("scan.pdf", "file", "application/pdf")]);

    // Which one has to be said.
    let unclear = passcloud(&dir, &["attach", "get", "Passport", "--print"]);
    assert!(!unclear.status.success() && unclear.stdout.is_empty());
    assert_eq!(ok(&dir, &["attach", "get", "Passport", "scan.pdf", "--print"]), "the first scan");

    let out = tmp.path().join("out.pdf");
    ok(&dir, &["attach", "get", "Passport", "scan.pdf", "-o", out.to_str().unwrap()]);
    assert_eq!(fs::read(&out).unwrap(), b"the first scan");
    fs::write(scan, b"a second scan").unwrap();
    ok(&dir, &["attach", "add", "Passport", scan, "--field", "file"]);
    let kept = passcloud(&dir, &["attach", "get", "Passport", "scan.pdf", "-o", out.to_str().unwrap()]);
    assert!(!kept.status.success());
    assert_eq!(fs::read(&out).unwrap(), b"the first scan");
    assert_eq!(ok(&dir, &["attach", "get", "Passport", "scan.pdf", "--print"]), "a second scan");

    assert!(!passcloud(&dir, &["attach", "remove", "Passport", "photo.png"]).status.success());
    ok(&dir, &["attach", "remove", "Passport", "photo.png", "--yes"]);
    let list = ok(&dir, &["attach", "list"]);
    assert!(list.contains("scan.pdf") && !list.contains("photo.png"), "{list}");
}

#[test]
fn two_computers_sync_through_a_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let (one, two, origin) = (tmp.path().join("one"), tmp.path().join("two"), tmp.path().join("origin.git"));
    let made = process::Command::new("git").args(["init", "-q", "--bare", "-b", "main"]).arg(&origin).status();
    assert!(made.unwrap().success());
    let origin = origin.to_str().unwrap();

    ok(&one, &["init", "--from", PROFILE]);
    ok(&one, &["add", "--template", "secure-note", "--title", "From one"]);
    assert!(ok(&one, &["sync", "status"]).contains("Not a git repository"));
    assert!(ok(&one, &["sync", "init", origin]).contains("Sent"));

    ok(&two, &["sync", "clone", origin]);
    assert!(ok(&two, &["list"]).contains("From one"));
    ok(&two, &["add", "--template", "secure-note", "--title", "From two"]);
    assert!(ok(&two, &["sync", "status"]).contains("Not committed: 1"));
    ok(&two, &["sync"]);
    assert!(ok(&one, &["sync", "pull"]).contains("Took in changes to 1 item."));
    assert!(ok(&one, &["list"]).contains("From two"));
    ok(&one, &["sync", "push"]);
    assert!(ok(&one, &["sync", "status"]).contains("To send: 0"));

    let refused = passcloud(&one, &["sync", "init", "https://token@github.com/a/b.git"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("Passcloud keeps none"));
}
