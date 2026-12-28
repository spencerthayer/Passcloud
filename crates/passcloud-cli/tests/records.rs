mod common;

use std::fs;

use common::Vault;

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

fn server(vault: &Vault) {
    vault.ok(&[
        "add",
        "--template",
        "server",
        "--set",
        "hostname=db1.example.com",
        "--set",
        "environment=Production",
        "--set",
        "ipv4=10.0.0.1",
        "--set",
        "ipv4=10.0.0.2",
    ]);
}

#[test]
fn adds_from_a_template_and_reads_fields_back() {
    let vault = Vault::new();
    server(&vault);
    assert_eq!(vault.field("db1.example.com (Production)", "hostname"), "db1.example.com");
    assert_eq!(vault.field("db1.example.com (Production)", "IPv4 addresses"), "10.0.0.1\n10.0.0.2");

    // A secret is read from standard input.
    vault.typed("sk_live_123\n", &["add", "--template", "api-credential", "--set", "service=Stripe", "--set", "key"]);
    assert_eq!(vault.field("Stripe", "key"), "sk_live_123");

    assert!(vault.refused(&["add", "--template", "nothing"]).contains("no template nothing"));
    assert!(vault.refused(&["add", "--template", "server"]).contains("Hostname"));
    assert!(vault.refused(&["add", "--template", "server", "--set", "nope=1"]).contains("no field nope"));
    let bad_port = vault.refused(&["add", "--template", "ssh-connection", "--set", "host=a", "--set", "port=seven"]);
    assert!(bad_port.contains("whole number"), "{bad_port}");
}

#[test]
fn a_secret_never_comes_from_the_command_line() {
    let vault = Vault::new();
    let refused = vault.refused(&["add", "--template", "api-credential", "--set", "service=S", "--set", "key=hunter2"]);
    assert!(refused.contains("not go on the command line") && !refused.contains("hunter2"), "{refused}");
    assert_eq!(vault.ok(&["list"]), "");
    assert_eq!(vault.run(&["add", "--template", "api-credential", "--set", "key"]).code, 1);
}

#[test]
fn a_login_with_a_website_and_no_password_makes_one() {
    let vault = Vault::new();
    vault.ok(&["add", "--template", "login", "--set", "websites=https://github.com", "--set", "username=spencer"]);
    let made = vault.ok(&["get", "github.com", "--print"]);
    assert_eq!(made.trim_end(), "?S'0[h{x3JHg^|D%");

    // Replacing a made password is confirmed.
    let refused = vault.with("kept\n", &["edit", "github.com", "--set", "password"]);
    assert!(refused.code == 1 && refused.err.contains("--yes"), "{}", refused.err);
    vault.typed("kept\n", &["edit", "github.com", "--set", "password", "--yes"]);
    assert_eq!(vault.field("github.com", "password"), "kept");
}

#[test]
fn shows_a_record_without_its_secrets() {
    let vault = Vault::new();
    vault.typed(
        "sk_live_123\n",
        &["add", "--template", "api-credential", "--set", "service=Stripe", "--set", "key", "--tag", "#pay"],
    );
    let shown = vault.ok(&["show", "stripe"]);
    assert!(shown.contains("Service: Stripe") && shown.contains("API key: ••••") && !shown.contains("sk_live"));
    let row = json(&vault.ok(&["show", "Stripe", "--json"]));
    assert_eq!((row["template"].as_str(), row["tags"][0].as_str()), (Some("api-credential"), Some("pay")));
    assert!(!row.to_string().contains("sk_live"));
    assert_eq!(vault.field(row["id"].as_str().unwrap(), "service"), "Stripe");
    assert!(vault.refused(&["show", "nothing"]).contains("No record matches"));
}

#[test]
fn edits_a_record() {
    let vault = Vault::new();
    server(&vault);
    let name = "db1.example.com (Production)";
    vault.ok(&["folder", "new", "Work"]);
    vault.ok(&["edit", name, "--title", "db1", "--set", "os=Debian", "--unset", "ipv4", "--folder", "Work"]);
    assert_eq!(vault.field("db1", "os"), "Debian");
    let row = json(&vault.ok(&["show", "db1", "--json"]));
    assert_eq!(row["folder"], "Work");
    assert!(!row.to_string().contains("10.0.0.1"));
    // Without a terminal there is nothing to ask at.
    assert!(vault.refused(&["edit", "db1"]).contains("Say what to change"));
    assert!(vault.refused(&["edit", "db1", "--set", "environment=Nowhere"]).contains("Environment"));
}

#[test]
fn trashes_restores_and_deletes() {
    let vault = Vault::new();
    server(&vault);
    let name = "db1.example.com (Production)";
    vault.ok(&["trash", name]);
    assert_eq!(vault.ok(&["list"]), "");
    assert!(vault.ok(&["list", "--trashed"]).contains(name));
    vault.ok(&["restore", name]);
    assert!(vault.ok(&["list"]).contains(name));

    assert!(vault.refused(&["delete", name]).contains("--yes"));
    vault.ok(&["trash", name]);
    vault.ok(&["delete", name, "--yes"]);
    let ran = vault.run(&["list", "--trashed"]);
    assert_eq!((ran.code, ran.out.as_str()), (0, ""));
}

#[test]
fn several_matches_are_named_by_id() {
    let vault = Vault::new();
    for _ in 0..2 {
        vault.ok(&["add", "--template", "server", "--set", "hostname=twin", "--title", "twin"]);
    }
    let refused = vault.refused(&["show", "twin"]);
    let id = refused.lines().nth(1).unwrap().split_whitespace().next().unwrap().to_owned();
    assert!(vault.ok(&["show", &id]).contains("twin"));
}

#[test]
fn templates_are_listed_shared_and_added() {
    let vault = Vault::new();
    assert!(vault.ok(&["templates"]).contains("ssh-key"));
    assert!(vault.ok(&["templates", "show", "login"]).contains("password"));
    let definition = vault.ok(&["templates", "export", "server"]);
    let builtin = vault.file("server.json", &definition);
    assert!(vault.refused(&["templates", "add", &builtin]).contains("built-in"));

    let mine = vault.file("pet.json", &definition.replace("\"id\": \"server\"", "\"id\": \"pet\""));
    vault.ok(&["templates", "add", &mine]);
    vault.ok(&["add", "--template", "pet", "--set", "hostname=rex"]);
    assert_eq!(json(&vault.ok(&["list", "--json", "--template", "pet"])).as_array().unwrap().len(), 1);
    vault.ok(&["templates", "remove", "pet"]);
    assert!(!vault.ok(&["templates"]).contains("pet "));
}

#[test]
fn folders_nest_and_keep_their_contents() {
    let vault = Vault::new();
    server(&vault);
    vault.ok(&["folder", "new", "Work"]);
    vault.ok(&["folder", "new", "Servers", "--parent", "Work"]);
    vault.ok(&["edit", "db1.example.com (Production)", "--folder", "Work/Servers"]);
    vault.ok(&["folder", "rename", "Servers", "Hosts"]);
    assert_eq!(vault.ok(&["folder"]), "Work\nWork / Hosts\n");
    assert!(vault.ok(&["list", "--folder", "Work"]).contains("db1"));
    assert!(vault.refused(&["folder", "remove", "Work / Hosts"]).contains("--yes"));
    vault.ok(&["folder", "remove", "Work / Hosts", "--yes"]);
    assert_eq!(vault.ok(&["folder", "list"]), "Work\n");
    assert!(vault.ok(&["list", "--folder", "Work"]).contains("db1"));
}

#[test]
fn tags_are_added_listed_and_removed() {
    let vault = Vault::new();
    server(&vault);
    let name = "db1.example.com (Production)";
    vault.ok(&["tag", "add", name, "prod", "#db", "PROD"]);
    assert_eq!(vault.ok(&["tag"]), "db    1\nprod  1\n");
    assert!(vault.ok(&["list", "--tag", "prod"]).contains("db1"));
    vault.ok(&["tag", "remove", name, "prod"]);
    assert_eq!(vault.ok(&["tag", "list"]), "db  1\n");
}

#[test]
fn searches_without_reading_secrets() {
    let vault = Vault::new();
    server(&vault);
    vault.typed("sk_live_123\n", &["add", "--template", "api-credential", "--set", "service=Stripe", "--set", "key"]);
    let found = json(&vault.ok(&["search", "stri", "--json"]));
    assert_eq!(found[0]["title"], "Stripe");
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert!(vault.ok(&["search", "type:server"]).contains("db1.example.com"));
    let ran = vault.run(&["search", "sk_live_123"]);
    assert_eq!((ran.code, ran.out.as_str()), (0, ""));
}

#[test]
fn gives_one_time_codes_and_never_the_secret() {
    let vault = Vault::new();
    // RFC 4226's secret, so counter 0 and 1 are known.
    let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    vault.typed(
        &format!("{secret}\n"),
        &[
            "add",
            "--template",
            "two-factor-authentication",
            "--title",
            "hotp",
            "--set",
            "type=HOTP",
            "--set",
            "hotp-secret",
        ],
    );
    assert_eq!(vault.ok(&["otp", "hotp", "--print"]), "755224\n");
    assert_eq!(vault.ok(&["otp", "hotp", "--print"]), "287082\n");

    vault.typed(&format!("{secret}\n"), &["add", "--template", "login", "--title", "totp", "--set", "totp"]);
    let code = vault.field("totp", "totp");
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()), "{code}");
    server(&vault);
    assert!(vault.refused(&["otp", "db1.example.com (Production)", "--print"]).contains("no one-time code"));
}

#[test]
fn generates_random_values_without_a_vault() {
    let vault = Vault::new();
    let generate = |args: &[&str]| {
        let all = [&["generate", "--print"], args].concat();
        vault.ok(&all).trim_end().to_owned()
    };
    assert_eq!(generate(&["--length", "32"]).chars().count(), 32);
    assert!(generate(&["--kind", "pin"]).bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(generate(&["--kind", "passphrase", "--words", "4", "--separator", " "]).split(' ').count(), 4);
    assert_eq!(generate(&["--kind", "token", "--bits", "128"]).len(), 32);
    assert_eq!(generate(&["--kind", "uuid"]).len(), 36);
    assert_eq!(generate(&["--kind", "recovery-codes", "--count", "3"]).lines().count(), 3);
    let elsewhere = vault.path("none");
    let ran = common::finish(assert_cmd::Command::cargo_bin("passcloud").unwrap().args([
        "--vault-dir",
        elsewhere.to_str().unwrap(),
        "generate",
        "--print",
    ]));
    assert!(ran.code == 0 && !elsewhere.exists(), "{}", ran.err);
}

#[test]
fn imports_other_programs_files() {
    let vault = Vault::new();
    let csv = vault.file("chrome.csv", "name,url,username,password,note\nHub,https://hub.test,me,pw-1,\n");
    vault.ok(&["import", &csv]);
    assert_eq!(vault.field("Hub", "password"), "pw-1");

    let env = vault.file("staging.env", "API_KEY=abc\n# comment\nPORT=8080\n");
    vault.ok(&["import", &env]);
    assert_eq!(vault.field("staging.env", "variables.API_KEY"), "abc");

    // From standard input, after the master password.
    vault.typed("s3cret\nuser: bob\n", &["import", "-", "--format", "pass", "--name", "web/mail.test.gpg"]);
    assert_eq!(vault.field("mail.test", "password"), "s3cret");

    let unknown = vault.file("x.bin", "\u{1}\u{2}");
    assert!(vault.refused(&["import", &unknown]).contains("not a file Passcloud knows"));
    assert!(vault.refused(&["import", &csv, "--format", "nope"]).contains("The formats are"));
}

#[test]
fn a_plaintext_export_has_to_be_asked_for() {
    let vault = Vault::new();
    vault.typed("sk_live_123\n", &["add", "--template", "api-credential", "--set", "service=Stripe", "--set", "key"]);
    let out = vault.path("all.json");
    let out = out.to_str().unwrap();
    for format in ["json", "csv", "otp-uris", "ssh-config"] {
        assert!(vault.refused(&["export", out, "--format", format]).contains("--yes-plaintext"));
        assert!(!vault.path("all.json").exists());
    }
    let ran = vault.run(&["export", out, "--format", "json", "--yes-plaintext"]);
    assert!(ran.code == 0 && ran.err.contains("plain text"), "{}", ran.err);
    assert!(fs::read_to_string(out).unwrap().contains("sk_live_123"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(out).unwrap().permissions().mode() & 0o777, 0o600);
    }

    // A KeePass database is locked with its own password, and comes back.
    let kdbx = vault.path("all.kdbx");
    let kdbx = kdbx.to_str().unwrap();
    vault.typed("other password\n", &["export", kdbx, "--format", "kdbx"]);
    let other = Vault::new();
    assert_eq!(other.with("wrong\n", &["import", kdbx]).code, 1);
    other.typed("other password\n", &["import", kdbx]);
    assert!(other.ok(&["list"]).contains("Stripe"));

    let environment = vault.file("dev.env", "TOKEN=t-1\n");
    vault.ok(&["import", &environment]);
    let env = vault.path("out.env");
    vault.ok(&["export", env.to_str().unwrap(), "--format", "env", "--record", "dev.env", "--yes-plaintext"]);
    assert!(fs::read_to_string(env).unwrap().contains("TOKEN="));
}

#[test]
fn reports_the_health_of_the_vault() {
    let vault = Vault::new();
    assert!(vault.ok(&["health"]).starts_with("Score 100 of 100"));
    for title in ["one", "two"] {
        vault.typed("password\n", &["add", "--template", "password", "--title", title, "--set", "password"]);
    }
    let report = json(&vault.ok(&["health", "--json"]));
    assert!(report["score"].as_u64().unwrap() < 100);
    assert!(report["findings"].as_array().unwrap().iter().any(|f| f["title"] == "one"));
    assert!(!report.to_string().contains("\"password\n"));
    assert!(vault.ok(&["health"]).contains("two"));
}

#[test]
fn lists_what_is_linked() {
    let vault = Vault::new();
    vault.ok(&["add", "--template", "ssh-key", "--title", "deploy"]);
    vault.ok(&["add", "--template", "server", "--set", "hostname=web", "--title", "web", "--set", "ssh-keys=deploy"]);
    assert!(vault.ok(&["related", "web"]).starts_with("to  SSH keys  deploy"));
    assert!(vault.ok(&["related", "deploy"]).starts_with("from  SSH keys  web"));
}
