//! Commands that start another program or fill its input: `run`, `inject`, `open` and `connect`.
#![cfg(unix)]

mod common;

use std::{env, fs};

use common::{MASTER, Vault, finish, script};

fn secrets(vault: &Vault) {
    let dotenv = vault.file("dev.env", "API_URL=https://api.test\nDB_PASSWORD=db pw\n");
    vault.ok(&["import", &dotenv]);
    vault.typed(
        "sk_live_123\n",
        &["add", "--template", "api-credential", "--title", "Stripe key", "--set", "service=Stripe", "--set", "key"],
    );
}

#[test]
fn run_puts_records_in_the_environment() {
    let vault = Vault::new();
    secrets(&vault);
    vault.ok(&["edit", "dev.env", "--set", "secrets=Stripe key"]);
    let out = vault.ok(&[
        "run",
        "--profile",
        "dev.env",
        "-e",
        "ONE=passcloud://Stripe key/key",
        "--",
        "sh",
        "-c",
        "echo \"$API_URL|$DB_PASSWORD|$STRIPE_KEY|$ONE\"",
    ]);
    assert_eq!(out, "https://api.test|db pw|sk_live_123|sk_live_123\n");

    // The program's exit status is ours.
    assert_eq!(vault.run(&["run", "--profile", "dev.env", "--", "sh", "-c", "exit 7"]).code, 7);
    assert!(vault.refused(&["run", "--", "true"]).contains("--profile"));
    assert!(vault.refused(&["run", "--profile", "Stripe key", "--", "true"]).contains("no variables"));
    assert!(vault.refused(&["run", "-e", "X=plain", "--", "true"]).contains("passcloud://"));
}

#[test]
fn inject_fills_references_in_a_template() {
    let vault = Vault::new();
    secrets(&vault);
    let template = vault.file(
        "app.tpl",
        "key=passcloud://Stripe%20key/key\nurl: \"passcloud://dev.env/variables.API_URL\".\n\
         db={{ passcloud://dev.env/variables.DB_PASSWORD }}\n",
    );
    let filled = "key=sk_live_123\nurl: \"https://api.test\".\ndb=db pw\n";
    assert_eq!(vault.ok(&["inject", &template, "--print"]), filled);
    let out = vault.path("app.conf");
    vault.ok(&["inject", &template, "--output", out.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(&out).unwrap(), filled);
    assert!(vault.refused(&["inject", &template, "--output", out.to_str().unwrap()]).contains("--yes"));
    assert_eq!(vault.typed("passcloud://dev.env/variables.API_URL", &["inject", "-", "--print"]), "https://api.test");

    let broken = vault.file("broken.tpl", "a=passcloud://dev.env/variables.API_URL\nb=passcloud://nothing/key\n");
    assert!(vault.refused(&["inject", &broken, "--print"]).contains("No record matches nothing"));
}

/// Runs with a folder of stand-ins before everything else on the path.
fn stand_in(vault: &Vault, program: &str, args: &[&str]) -> common::Ran {
    let bin = vault.path("bin");
    fs::create_dir_all(&bin).unwrap();
    let log = vault.path("called");
    script(&bin.join(program), &format!("printf '%s\\n' \"$@\" > '{}'", log.display()));
    let path = env::join_paths([bin].into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
    finish(vault.command(args).env("PATH", path).write_stdin(MASTER))
}

#[test]
fn open_starts_the_browser_on_the_website() {
    let vault = Vault::new();
    vault.ok(&["add", "--template", "login", "--set", "websites=https://github.com/login", "--title", "hub"]);
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let ran = stand_in(&vault, program, &["open", "hub"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(fs::read_to_string(vault.path("called")).unwrap(), "https://github.com/login\n");
}

#[test]
fn connect_starts_ssh_and_refuses_an_option_for_a_host() {
    let vault = Vault::new();
    vault.ok(&[
        "add",
        "--template",
        "ssh-connection",
        "--title",
        "box",
        "--set",
        "host=box.test",
        "--set",
        "username=root",
        "--set",
        "port=2222",
    ]);
    let ran = stand_in(&vault, "ssh", &["connect", "box"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(fs::read_to_string(vault.path("called")).unwrap(), "-p\n2222\n-l\nroot\n--\nbox.test\n");

    vault.ok(&[
        "add",
        "--template",
        "ssh-connection",
        "--title",
        "evil",
        "--set",
        "host=box.test",
        "--set",
        "username=-oProxyCommand=x",
    ]);
    let ran = stand_in(&vault, "ssh", &["connect", "evil"]);
    assert!(ran.code == 1 && ran.err.contains("can't be used"), "{}", ran.err);
}

#[test]
fn edit_asks_field_by_field_at_a_terminal() -> Result<(), Box<dyn std::error::Error>> {
    let vault = Vault::new();
    vault.typed("old\n", &["add", "--template", "password", "--title", "door", "--set", "password"]);
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "stty rows 40 cols 120 && exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_passcloud")]);
    command.arg("--vault-dir").arg(vault.dir()).args(["edit", "door"]);
    command.env("PASSCLOUD_NO_KEYCHAIN", "1").env("PASSCLOUD_STATE_DIR", vault.path("state"));
    let mut p = rexpect::session::spawn_command(command, Some(10_000))?;
    for (prompt, answer) in [
        ("Master password: ", MASTER.trim_end()),
        ("Title [door]: ", ""),
        ("Password [", "new secret"),
        ("Service []: ", "front gate"),
        ("Purpose []: ", ""),
        ("Rotation date []: ", ""),
        ("Notes []: ", ""),
    ] {
        p.exp_string(prompt)?;
        p.send_line(answer)?;
    }
    let shown = p.exp_string("Saved door.")?;
    assert!(!shown.contains("new secret"));
    assert_eq!(vault.field("door", "password"), "new secret");
    assert_eq!(vault.field("door", "service"), "front gate");
    Ok(())
}
