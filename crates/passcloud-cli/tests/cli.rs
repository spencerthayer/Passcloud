use std::{fs, path::Path};

use assert_cmd::Command;

const MASTER: &str = "correct horse battery staple\n";
const V3_BACKUP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../passcloud-core/tests/v3-backup.json");

struct Ran {
    code: i32,
    out: String,
    err: String,
}

fn run_as(master: &str, dir: &Path, args: &[&str]) -> Ran {
    let output = Command::cargo_bin("passcloud")
        .unwrap()
        .arg("--vault-dir")
        .arg(dir)
        .arg("--master-stdin")
        .args(args)
        .write_stdin(master)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    Ran { code: output.status.code().unwrap(), out: text(output.stdout), err: text(output.stderr) }
}

fn run(dir: &Path, args: &[&str]) -> Ran {
    run_as(MASTER, dir, args)
}

/// Runs a command that has to work, and returns what it printed.
fn ok(dir: &Path, args: &[&str]) -> String {
    let ran = run(dir, args);
    assert_eq!(ran.code, 0, "{args:?}: {}", ran.err);
    ran.out
}

#[test]
fn makes_passwords_without_a_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("vault");
    let ran = run(&dir, &["get", "https://www.GitHub.com/login", "spencer", "--print"]);
    assert_eq!((ran.code, ran.out.as_str()), (0, "|7[0!n>V6&/MD9u8\n"));
    assert_eq!(ran.err, "github.com is not saved. Used the default recipe.\n");
    assert_eq!(ok(&dir, &["get", "github.com", "spencer", "--print", "--type", "pin", "--length", "6"]), "889855\n");
    assert_eq!(ok(&dir, &["get", "github.com", "--print", "--year", "2026"]), "$6CBpnY;Uk_TFzsG\n");
    assert_eq!(ok(&dir, &["fingerprint"]), "maroon outsmart\n");
    assert!(!dir.exists());
}

#[test]
fn saved_recipes_are_used_and_changes_are_confirmed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let second = ok(dir, &["get", "github.com", "spencer", "--print", "--counter", "2"]);
    ok(dir, &["save", "github.com", "spencer"]);
    let refused = run(dir, &["save", "github.com", "--counter", "2"]);
    assert_eq!(refused.code, 1);
    assert!(refused.err.contains("different password") && refused.err.contains("--yes"));
    assert_eq!(ok(dir, &["get", "github.com", "--print"]), "|7[0!n>V6&/MD9u8\n");

    ok(dir, &["save", "github.com", "--counter", "2", "--yes"]);
    assert_eq!(ok(dir, &["get", "github.com", "--print"]), second);
    // A new name does not change the password, so there is nothing to confirm.
    ok(dir, &["save", "github.com", "--title", "GitHub", "--tag", "work"]);
    assert_eq!(ok(dir, &["get", "GitHub", "--print"]), second);
    assert_eq!(ok(dir, &["list"]), "GitHub  spencer  16 characters  work\n");

    assert_eq!(run(dir, &["remove", "github.com"]).code, 1);
    ok(dir, &["remove", "github.com", "--yes"]);
    assert_eq!(ok(dir, &["list"]), "");
}

#[test]
fn asks_which_login_when_there_are_several() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["save", "github.com", "spencer"]);
    ok(tmp.path(), &["save", "github.com", "work"]);
    let ran = run(tmp.path(), &["get", "github.com", "--print"]);
    assert_eq!((ran.code, ran.out.as_str()), (1, ""));
    assert!(ran.err.contains("spencer, work"));
    assert_eq!(ok(tmp.path(), &["get", "github.com", "Spencer", "--print"]), "|7[0!n>V6&/MD9u8\n");
}

#[test]
fn v3_backups_and_archives_come_in() {
    let tmp = tempfile::tempdir().unwrap();
    let (one, two, file) = (tmp.path().join("1"), tmp.path().join("2"), tmp.path().join("all.passcloud"));
    let file = file.to_str().unwrap();
    assert!(run(&one, &["import", V3_BACKUP]).err.starts_with("Added 7, updated 0"));
    ok(&one, &["export", file]);
    assert_eq!(run(&one, &["export", file]).code, 1);
    ok(&two, &["import", file]);
    let listed = ok(&two, &["list", "--json"]);
    assert_eq!(listed, ok(&one, &["list", "--json"]));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&listed).unwrap().as_array().unwrap().len(), 7);
    assert!(!listed.contains("|7[0!n>V6&/MD9u8"));
    assert_eq!(ok(&two, &["get", "github.com", "spencer", "--print"]), "|7[0!n>V6&/MD9u8\n");
    assert_eq!(run(&one, &["import", "/no/such/file"]).code, 1);
}

#[test]
fn a_wrong_master_password_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    ok(tmp.path(), &["save", "github.com"]);
    let header = fs::read(tmp.path().join("vault.json")).unwrap();
    for args in [&["list"][..], &["save", "x.com"], &["import", V3_BACKUP], &["get", "x.com", "--print"]] {
        let ran = run_as("wrong\n", tmp.path(), args);
        assert_eq!((ran.code, ran.out.as_str()), (1, ""));
        assert!(ran.err.contains("different master password"), "{}", ran.err);
    }
    assert_eq!(fs::read(tmp.path().join("vault.json")).unwrap(), header);
    assert_eq!(fs::read_dir(tmp.path().join("items")).unwrap().count(), 1);
}

#[test]
fn wrong_usage_is_told_apart() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(run(tmp.path(), &["get", "x.com", "--master", "secret"]).code, 2);
    let ran = run(tmp.path(), &["get", "x.com", "--print", "--type", "pin", "--length", "5"]);
    assert_eq!((ran.code, ran.err.as_str()), (1, "Lengths for this type: 4, 6, 8.\n"));
    assert_eq!(run_as("\n", tmp.path(), &["fingerprint"]).err, "Type your master password.\n");
    let none = run(tmp.path(), &["get", "x.com", "--print", "--letters", "off", "--digits", "off", "--symbols", "off"]);
    assert_eq!((none.code, none.err.as_str()), (1, "Enable at least one character set.\n"));
}
