//! Action sequences, and a `pass` or `passage` store read where it is.

mod common;

use common::Vault;

#[test]
fn a_record_holds_a_checked_action_sequence() {
    let vault = Vault::new();
    vault
        .typed("pw\n", &["add", "--template", "login", "--title", "Mail", "--set", "username=me", "--set", "password"]);
    let steps = ["type:Username", "key:tab", "delay:200", "type:password", "key:enter"];
    let mut set = vec!["sequence", "set", "Mail"];
    set.extend(steps);
    vault.ok(&set);
    assert_eq!(
        vault.ok(&["sequence", "show", "Mail"]),
        "type:username\nkey:tab\ndelay:200\ntype:password\nkey:enter\n"
    );
    assert_eq!(
        vault.ok(&["sequence", "show", "Mail", "--json"]).trim_end(),
        r#"[{"type":"username"},{"key":"tab"},{"delay":200},{"type":"password"},{"key":"enter"}]"#
    );

    for (step, why) in [
        ("key:escape", "not a step"),
        ("run:rm", "not a step"),
        ("delay:0", "milliseconds"),
        ("delay:10001", "milliseconds"),
        ("type:nothing", "no field nothing"),
    ] {
        assert!(vault.refused(&["sequence", "set", "Mail", step]).contains(why), "{step}");
    }
    // What was saved another way is checked when read.
    vault.ok(&["edit", "Mail", "--set", r#"action-sequence=[{"command":"rm"}]"#]);
    assert!(vault.refused(&["sequence", "show", "Mail"]).contains("not type, key or delay"));

    vault.ok(&["sequence", "remove", "Mail"]);
    assert!(vault.refused(&["sequence", "show", "Mail"]).contains("no action sequence"));
}

#[cfg(unix)]
mod store {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::Path,
        process::{Command, Stdio},
    };

    use super::common::{MASTER, Ran, Vault, finish, script};

    const SEED: &str = "JBSWY3DPEHPK3PXP";

    fn run(vault: &Vault, set: (&str, &Path), args: &[&str]) -> Ran {
        finish(vault.command(args).env(set.0, set.1).write_stdin(MASTER))
    }

    fn ok(vault: &Vault, set: (&str, &Path), args: &[&str]) -> String {
        let ran = run(vault, set, args);
        assert_eq!(ran.code, 0, "{args:?}: {}", ran.err);
        ran.out
    }

    /// Every file of a folder with its content, to see that nothing was written.
    fn files(folder: &Path) -> Vec<(String, Vec<u8>)> {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_symlink() {
                found.push((path.display().to_string(), Vec::new()));
            } else if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.push((path.display().to_string(), fs::read(&path).unwrap()));
            }
        }
        found.sort();
        found
    }

    /// A GnuPG home of its own, whose agent is stopped at the end.
    struct Gpg(tempfile::TempDir);

    impl Gpg {
        fn new() -> Option<Self> {
            // Short, since gpg-agent's socket lives in it and socket paths are limited.
            let home = tempfile::Builder::new().prefix("pc").tempdir_in("/tmp").unwrap();
            let gpg = Self(home);
            let user = "Passcloud test <test@example.invalid>";
            let made = gpg.command("gpg").args(["--batch", "--passphrase", "", "--quick-gen-key", user]).status();
            match made {
                Ok(status) => assert!(status.success()),
                Err(_) => return None,
            }
            Some(gpg)
        }

        fn command(&self, program: &str) -> Command {
            let mut command = Command::new(program);
            command.env("GNUPGHOME", self.0.path()).stdout(Stdio::null()).stderr(Stdio::null());
            command
        }

        fn encrypt(&self, text: &str, to: &Path) {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            let plain = self.0.path().join("plain");
            fs::write(&plain, text).unwrap();
            let status = self
                .command("gpg")
                .args(["--batch", "--yes", "--trust-model", "always", "-r", "test@example.invalid", "-o"])
                .arg(to)
                .arg("-e")
                .arg(&plain)
                .status()
                .unwrap();
            assert!(status.success());
            fs::remove_file(plain).unwrap();
        }
    }

    impl Drop for Gpg {
        fn drop(&mut self) {
            let _ = self.command("gpgconf").args(["--kill", "gpg-agent"]).status();
        }
    }

    #[test]
    fn a_pass_store_is_read_in_place_and_imported() {
        let Some(gpg) = Gpg::new() else {
            eprintln!("skipped: there is no gpg here");
            return;
        };
        let vault = Vault::new();
        let store = vault.path("store");
        let entry = format!("hunter2-pass\nuser: octocat\napi key: k-123456\notpauth://totp/x?secret={SEED}\n");
        gpg.encrypt(&entry, &store.join("web/github.com.gpg"));
        gpg.encrypt("wifi-secret\n", &store.join("home wifi.gpg"));
        gpg.encrypt("elsewhere\n", &vault.path("outside.gpg"));
        symlink(vault.path("outside.gpg"), store.join("escape.gpg")).unwrap();
        fs::write(store.join(".gpg-id"), "test@example.invalid\n").unwrap();
        let before = files(&store);

        let set = ("GNUPGHOME", gpg.0.path());
        let at = store.to_str().unwrap();
        let listed = run(&vault, set, &["pass", "list", "--store", at]);
        assert_eq!(listed.out, "home wifi\nweb/github.com\n");
        assert!(listed.err.contains("weaker than a Passcloud vault") && listed.err.contains("Left out 1"));
        assert!(ok(&vault, set, &["pass", "list", "--store", at, "--json"]).contains(r#""provider": "pass""#));

        let get = |field: &[&str]| {
            let mut args = vec!["pass", "get", "web/github.com", "--print", "--store", at];
            args.extend(field);
            ok(&vault, set, &args)
        };
        assert_eq!(get(&[]), "hunter2-pass\n");
        assert_eq!(get(&["--field", "username"]), "octocat\n");
        assert_eq!(get(&["--field", "api key"]), "k-123456\n");
        let code = get(&["--field", "otp"]);
        assert!(code.trim_end().len() == 6 && code.trim_end().bytes().all(|b| b.is_ascii_digit()), "{code}");
        for name in ["escape", "../outside", "nothing"] {
            let ran = run(&vault, set, &["pass", "get", name, "--print", "--store", at]);
            assert_eq!((ran.code, ran.out.as_str()), (1, ""), "{name}");
        }
        // Nothing is in the vault until it is imported.
        assert_eq!(ok(&vault, set, &["list"]), "");

        ok(&vault, set, &["pass", "import", "web", "--store", at]);
        assert_eq!(vault.field("github.com", "password"), "hunter2-pass");
        assert_eq!(vault.field("github.com", "username"), "octocat");
        assert!(!vault.ok(&["list"]).contains("wifi"));
        assert_eq!(files(&store), before);
    }

    #[test]
    fn a_passage_store_is_decrypted_by_age() {
        let vault = Vault::new();
        let bin = vault.path("bin");
        let store = vault.path("store");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&store).unwrap();
        // Stands in for age: takes exactly these arguments, and "decrypts" by copying.
        script(
            &bin.join("age"),
            r#"[ "$1 $2 $4" = "--decrypt --identity --" ] || exit 1
cat "$5""#,
        );
        fs::write(store.join("mail; rm -rf x.age"), "from-age\n").unwrap();
        let identity = vault.file("identities", "AGE-SECRET-KEY\n");
        let path = env::join_paths([bin].into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
        let args =
            ["pass", "get", "mail; rm -rf x", "--print", "--store", store.to_str().unwrap(), "--identity", &identity];
        assert_eq!(ok(&vault, ("PATH", Path::new(&path)), &args), "from-age\n");
    }
}
