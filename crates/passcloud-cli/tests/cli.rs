use std::{fs, path::Path};

use assert_cmd::Command;

const MASTER: &str = "correct horse battery staple\n";
/// A fixed profile, so that the passwords are the same every run.
const PROFILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profile.json");
/// The password of spencer at github.com under that profile and [`MASTER`].
const VECTOR: &str = "?S'0[h{x3JHg^|D%";

struct Ran {
    code: i32,
    out: String,
    err: String,
}

fn run_as(master: &str, dir: &Path, args: &[&str]) -> Ran {
    let output = Command::cargo_bin("passcloud")
        .unwrap()
        // Never the real keychain or the real user data.
        .env("PASSCLOUD_NO_KEYCHAIN", "1")
        .env("PASSCLOUD_STATE_DIR", dir.parent().unwrap().join("state"))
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

/// A new vault with the fixed profile.
fn init(dir: &Path) {
    ok(dir, &["init", "--from", PROFILE]);
}

fn get(dir: &Path, args: &[&str]) -> String {
    ok(dir, &[&["get"], args, &["--print"]].concat())
}

#[test]
fn needs_a_vault_and_makes_passwords_for_unsaved_sites() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("vault");
    let none = run(&dir, &["get", "github.com", "--print"]);
    assert_eq!(none.code, 1);
    assert!(none.err.contains("passcloud init") && !dir.exists(), "{}", none.err);
    init(&dir);

    let ran = run(&dir, &["get", "https://www.GitHub.com/login", "spencer", "--print"]);
    assert_eq!((ran.code, ran.out.trim_end()), (0, VECTOR));
    assert_eq!(ran.err, "github.com is not saved. Used the default recipe.\n");
    let pin = get(&dir, &["github.com", "spencer", "--type", "pin", "--length", "6"]);
    assert!(pin.trim_end().len() == 6 && pin.trim_end().bytes().all(|b| b.is_ascii_digit()), "{pin}");
    assert_eq!(ok(&dir, &["fingerprint"]).split_whitespace().count(), 2);
    assert_eq!(ok(&dir, &["list"]), "");
}

#[test]
fn a_new_profile_makes_its_own_passwords() {
    let tmp = tempfile::tempdir().unwrap();
    let (one, two) = (tmp.path().join("1"), tmp.path().join("2"));
    ok(&one, &["init"]);
    ok(&two, &["init", "--memory", "128"]);
    assert_ne!(get(&one, &["github.com", "spencer"]), get(&two, &["github.com", "spencer"]));
    assert!(ok(&two, &["profile"]).contains("\"memoryKiB\":131072"));
    assert!(run(&one, &["init"]).err.contains("already a vault"));
    assert_eq!(run(&tmp.path().join("3"), &["init", "--memory", "32"]).code, 2);

    // The profile is what another computer needs.
    let profile = tmp.path().join("profile.json");
    fs::write(&profile, ok(&two, &["profile"])).unwrap();
    let three = tmp.path().join("4");
    ok(&three, &["init", "--from", profile.to_str().unwrap()]);
    assert_eq!(get(&three, &["github.com", "spencer"]), get(&two, &["github.com", "spencer"]));
}

#[test]
fn high_security_needs_the_recovery_file() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, file) = (tmp.path().join("vault"), tmp.path().join("recovery.txt"));
    let file = file.to_str().unwrap();
    assert!(run(&dir, &["init", "--high-security"]).err.contains("--recovery-secret-file"));
    assert!(!dir.exists());
    ok(&dir, &["init", "--high-security", "--recovery-secret-file", file]);
    let secret = fs::read_to_string(file).unwrap();
    assert!(secret.starts_with("PC1-"));

    let with = get(&dir, &["github.com", "--recovery-secret-file", file]);
    // Or as the second line of standard input.
    let typed = run_as(&format!("{MASTER}{secret}"), &dir, &["get", "github.com", "--print"]);
    assert_eq!(typed.out, with);
    for (master, args) in [
        (MASTER.to_owned(), vec!["list"]),
        (format!("{MASTER}PC1-nonsense\n"), vec!["list"]),
        (format!("{MASTER}{}\n", *passcloud_core::RecoverySecret::generate().reveal()), vec!["list"]),
    ] {
        let ran = run_as(&master, &dir, &args);
        assert_eq!((ran.code, ran.out.as_str()), (1, ""), "{}", ran.err);
    }
    // A second high-security vault does not write over the first one's secret.
    let again = run(&tmp.path().join("2"), &["init", "--high-security", "--recovery-secret-file", file]);
    assert!(again.err.contains("exists") && fs::read_to_string(file).unwrap() == secret);

    // Neither export holds it.
    let backup = tmp.path().join("all.passcloud");
    ok(&dir, &["export", backup.to_str().unwrap(), "--recovery-secret-file", file]);
    for text in [fs::read_to_string(backup).unwrap(), ok(&dir, &["profile", "--recovery-secret-file", file])] {
        assert!(!text.contains(secret.trim_end()));
    }
}

#[test]
fn rekeying_keeps_every_password() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    ok(dir, &["save", "github.com", "spencer"]);
    let header = fs::read(dir.join("vault.json")).unwrap();
    assert_eq!(run_as("wrong\n", dir, &["rekey"]).code, 1);
    assert_eq!(fs::read(dir.join("vault.json")).unwrap(), header);
    ok(dir, &["rekey", "--memory", "128"]);
    assert_ne!(fs::read(dir.join("vault.json")).unwrap(), header);
    assert_eq!(get(dir, &["github.com"]).trim_end(), VECTOR);
}

#[test]
fn saved_recipes_are_used_and_changes_are_confirmed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    let second = get(dir, &["github.com", "spencer", "--counter", "2"]);
    ok(dir, &["save", "github.com", "spencer"]);
    let refused = run(dir, &["save", "github.com", "--counter", "2"]);
    assert_eq!(refused.code, 1);
    assert!(refused.err.contains("different password") && refused.err.contains("--yes"));
    assert_eq!(get(dir, &["github.com"]).trim_end(), VECTOR);

    ok(dir, &["save", "github.com", "--counter", "2", "--yes"]);
    assert_eq!(get(dir, &["github.com"]), second);
    // A new name does not change the password, so there is nothing to confirm.
    ok(dir, &["save", "github.com", "--title", "GitHub", "--tag", "work"]);
    assert_eq!(get(dir, &["GitHub"]), second);
    assert_eq!(ok(dir, &["list"]), "GitHub  spencer  16 characters  work\n");

    assert_eq!(run(dir, &["remove", "github.com"]).code, 1);
    ok(dir, &["remove", "github.com", "--yes"]);
    assert_eq!(ok(dir, &["list"]), "");
}

#[test]
fn asks_which_login_when_there_are_several() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    ok(dir, &["save", "github.com", "spencer"]);
    ok(dir, &["save", "github.com", "work"]);
    let ran = run(dir, &["get", "github.com", "--print"]);
    assert_eq!((ran.code, ran.out.as_str()), (1, ""));
    assert!(ran.err.contains("spencer, work"));
    assert_eq!(get(dir, &["github.com", "Spencer"]).trim_end(), VECTOR);
}

#[test]
fn backups_restore_and_merge() {
    let tmp = tempfile::tempdir().unwrap();
    let (one, two, file) = (tmp.path().join("1"), tmp.path().join("2"), tmp.path().join("all.passcloud"));
    let file = file.to_str().unwrap();
    init(&one);
    ok(&one, &["save", "github.com", "spencer"]);
    ok(&one, &["export", file]);
    assert_eq!(run(&one, &["export", file]).code, 1);
    assert_eq!(run_as("wrong\n", &two, &["init", "--from", file]).code, 1);
    assert!(!two.exists());
    ok(&two, &["init", "--from", file]);
    assert_eq!(ok(&two, &["list", "--json"]), ok(&one, &["list", "--json"]));
    assert!(!ok(&two, &["list", "--json"]).contains(VECTOR));
    assert_eq!(get(&two, &["github.com", "spencer"]).trim_end(), VECTOR);

    ok(&two, &["save", "x.com"]);
    ok(&two, &["export", file, "--yes"]);
    assert!(run(&one, &["import", file]).err.starts_with("Added 1, updated 0, 1 already"));
    // A backup of another profile would turn its recipes into other passwords.
    let other = tmp.path().join("3");
    ok(&other, &["init"]);
    assert!(run(&other, &["import", file]).err.contains("another derivation profile"));
    assert_eq!(run(&one, &["import", "/no/such/file"]).code, 1);
}

#[test]
fn a_wrong_master_password_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    ok(dir, &["save", "github.com"]);
    let header = fs::read(dir.join("vault.json")).unwrap();
    for args in [&["list"][..], &["save", "x.com"], &["get", "x.com", "--print"]] {
        let ran = run_as("wrong\n", dir, args);
        assert_eq!((ran.code, ran.out.as_str()), (1, ""));
        assert!(ran.err.contains("Wrong master password"), "{}", ran.err);
    }
    assert_eq!(fs::read(dir.join("vault.json")).unwrap(), header);
    // The settings a restore writes, and the saved site.
    assert_eq!(fs::read_dir(dir.join("items")).unwrap().count(), 2);
}

#[test]
fn wrong_usage_is_told_apart() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    assert_eq!(run(dir, &["get", "x.com", "--master", "secret"]).code, 2);
    let ran = run(dir, &["get", "x.com", "--print", "--type", "pin", "--length", "5"]);
    assert_eq!((ran.code, ran.err.as_str()), (1, "Lengths for this type: 4, 6, 8.\n"));
    assert_eq!(run_as("\n", dir, &["fingerprint"]).err, "Type your master password.\n");
    let none = run(dir, &["get", "x.com", "--print", "--letters", "off", "--digits", "off", "--symbols", "off"]);
    assert_eq!((none.code, none.err.as_str()), (1, "Enable at least one character set.\n"));
    let extra = run(dir, &["list", "--recovery-secret-file", "/tmp/x"]);
    assert_eq!(extra.err, "This vault has no recovery secret.\n");
}

#[test]
fn settings_are_listed_changed_and_travel_in_the_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    assert_eq!(ok(dir, &["settings"]), "logins-ignore-case  on\nignore-www          on\n");
    ok(dir, &["settings", "ignore-www", "off"]);
    assert_eq!(ok(dir, &["settings"]), "logins-ignore-case  on\nignore-www          off\n");
    let ran = run(dir, &["get", "www.github.com", "--print"]);
    assert_eq!(ran.err, "www.github.com is not saved. Used the default recipe.\n");
    assert_ne!(ran.out, run(dir, &["get", "github.com", "--print"]).out);
    assert!(run(dir, &["settings", "ask-for-secret", "on"]).err.contains("Only a High Security vault"));
    assert_eq!(run(dir, &["settings", "ignore-www"]).code, 2);

    let profile = tmp.path().join("profile.json");
    fs::write(&profile, ok(dir, &["profile"])).unwrap();
    let other = tmp.path().join("other");
    ok(&other, &["init", "--from", profile.to_str().unwrap()]);
    assert_eq!(ok(&other, &["settings"]), ok(dir, &["settings"]));
}

#[test]
fn a_new_vault_needs_a_long_master_password() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    let ran = run_as("too short\n", dir, &["init"]);
    assert_eq!(ran.code, 1);
    assert!(ran.err.contains("at least 12") && !dir.exists(), "{}", ran.err);
    assert!(run(dir, &["init", "--ask-for-secret"]).err.contains("Only a High Security vault"));
}

#[test]
fn an_older_folder_put_back_over_a_newer_one_is_healed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = &tmp.path().join("vault");
    init(dir);
    ok(dir, &["save", "github.com"]);
    let old: Vec<_> = fs::read_dir(dir.join("items"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), fs::read(path).unwrap()))
        .collect();
    ok(dir, &["save", "x.com"]);
    fs::remove_dir_all(dir.join("items")).unwrap();
    fs::create_dir(dir.join("items")).unwrap();
    for (path, bytes) in old {
        fs::write(path, bytes).unwrap();
    }

    let ran = run(dir, &["list"]);
    assert!(ran.err.contains("older copy") && ran.out.contains("x.com"), "{}{}", ran.out, ran.err);
    assert_eq!(run(dir, &["list"]).err, "");
}
