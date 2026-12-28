//! `passcloud mcp` over JSON-RPC: nothing without a grant, and no stored secret in any answer.
#![cfg(unix)]

mod common;

use std::fs;

use assert_cmd::Command;
use common::{MASTER, Ran, Vault, finish, script};
use serde_json::{Value, json};

const KEY: &str = "sk_live_9aF3kQ7zXw2";
const PASSWORD: &str = "Tr0ub4dor&3-horse";
const SEED: &str = "JBSWY3DPEHPK3PXP";

/// Every way the tests would recognise a stored secret.
const SECRETS: &[&str] = &[KEY, PASSWORD, SEED, "c2tfbGl2ZV85YUYza1E3elh3", "736b5f6c6976655f"];

fn vault() -> Vault {
    let vault = Vault::new();
    vault.typed(
        &format!("{KEY}\n"),
        &["add", "--template", "api-credential", "--title", "Stripe", "--set", "service=Stripe", "--set", "key"],
    );
    vault.typed(
        &format!("{PASSWORD}\n{SEED}\n"),
        &[
            "add",
            "--template",
            "login",
            "--title",
            "GitHub",
            "--set",
            "username=spencer",
            "--set",
            "password",
            "--set",
            "totp",
        ],
    );
    vault
}

fn call(id: u32, tool: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
}

/// Sends the messages to a server and returns its answers, having checked that nothing it wrote holds a
/// secret.
fn serve(vault: &Vault, messages: &[Value]) -> (Vec<Value>, Ran) {
    let input: String = messages.iter().map(|message| format!("{message}\n")).collect();
    let mut command = vault.command(&["mcp"]);
    command.env("FROM_THE_CLIENT", "injected").write_stdin(format!("{MASTER}{input}"));
    let ran = finish(&mut command);
    assert_eq!(ran.code, 0, "{}", ran.err);
    for secret in SECRETS {
        assert!(!ran.out.contains(secret), "{secret} in {}", ran.out);
        assert!(!ran.err.contains(secret), "{secret} in {}", ran.err);
    }
    (ran.out.lines().map(|line| serde_json::from_str(line).unwrap()).collect(), ran)
}

/// What a tool answered, and whether it failed.
fn answer(reply: &Value) -> (Value, bool) {
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
    (serde_json::from_str(text).unwrap_or_else(|_| text.into()), result["isError"].as_bool().unwrap())
}

fn tool(vault: &Vault, name: &str, arguments: Value) -> (Value, bool) {
    answer(&serve(vault, &[call(1, name, arguments)]).0[0])
}

#[test]
fn a_new_vault_grants_nothing() {
    let vault = vault();
    assert_eq!(tool(&vault, "list_records", json!({})), (json!({ "records": [] }), false));
    assert_eq!(tool(&vault, "list_operations", json!({})), (json!({ "operations": [], "totp": [] }), false));
    let (why, failed) = tool(&vault, "totp_code", json!({ "record": "GitHub" }));
    assert!(failed && why.as_str().unwrap().contains("granted"), "{why}");
    assert!(tool(&vault, "run_operation", json!({ "name": "deploy" })).1);
}

#[test]
fn granted_operations_work_and_show_no_secret() {
    let vault = vault();
    let folder = vault.path("").to_str().unwrap().to_owned();
    let program = vault.path("leak.sh");
    script(
        &program,
        r#"echo "$API_KEY"; echo "$API_KEY" | base64; printf %s "$PASSWORD" >&2
echo "client=${FROM_THE_CLIENT-absent} args=$#"; pwd"#,
    );
    let program = program.to_str().unwrap();
    let env = ["--env", "API_KEY=passcloud://Stripe/key", "--env", "PASSWORD=passcloud://GitHub/password"];
    let grant = |name: &str, extra: &[&str], command: &[&str]| {
        let mut args = vec!["mcp", "grant", "run", name, "--cwd", &folder];
        args.extend(env);
        args.extend(extra);
        args.push("--");
        args.extend(command);
        vault.ok(&args);
    };
    grant("leak", &["--output"], &[program]);
    grant("quiet", &[], &[program]);
    grant("slow", &["--output", "--timeout", "1"], &["sleep", "30"]);
    vault.ok(&["mcp", "grant", "totp", "GitHub"]);

    let listed = vault.ok(&["mcp", "grants"]);
    assert!(listed.contains("run       leak:") && listed.contains("totp      GitHub"), "{listed}");
    assert!(!listed.contains(KEY));

    let messages = [
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(2, "list_records", json!({})),
        call(3, "list_operations", json!({})),
        call(4, "run_operation", json!({ "name": "leak", "arguments": ["extra"] })),
        call(5, "run_operation", json!({ "name": "quiet" })),
        call(6, "run_operation", json!({ "name": "slow" })),
        call(7, "totp_code", json!({ "record": "github" })),
        // A value is not something a search can find.
        call(8, "list_records", json!({ "query": "spencer" })),
        call(9, "list_records", json!({ "query": "stripe api" })),
        json!({ "jsonrpc": "2.0", "id": 10, "method": "resources/list" }),
        json!({ "jsonrpc": "2.0", "id": 11, "method": "ping" }),
    ];
    let (replies, ran) = serve(&vault, &messages);
    let ids: Vec<u64> = replies.iter().map(|reply| reply["id"].as_u64().unwrap()).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-03-26");
    let tools: Vec<&str> =
        replies[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(tools, ["list_records", "list_operations", "run_operation", "totp_code"]);

    let records = answer(&replies[2]).0;
    let titles: Vec<&str> =
        records["records"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
    assert!(titles.contains(&"Stripe") && titles.contains(&"GitHub"), "{records}");
    assert!(!records.to_string().contains("spencer"));

    let operations = answer(&replies[3]).0;
    assert_eq!(operations["operations"][0]["env"]["API_KEY"], "passcloud://Stripe/key");

    let (leak, failed) = answer(&replies[4]);
    assert!(!failed && leak["exitCode"] == 0 && leak["output"] == "returned", "{leak}");
    let out = leak["stdout"].as_str().unwrap();
    assert!(out.starts_with("[secret]\n[secret]"), "{out}");
    assert!(out.contains("client=absent args=0"), "{out}");
    assert_eq!(leak["stderr"], "[secret]");

    assert_eq!(answer(&replies[5]).0, json!({ "exitCode": 0, "output": "not granted" }));
    assert_eq!(answer(&replies[6]).0, json!({ "timedOut": true }));

    let (code, failed) = answer(&replies[7]);
    let digits = code["code"].as_str().unwrap();
    assert!(!failed && digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()), "{code}");

    assert_eq!(answer(&replies[8]).0, json!({ "records": [] }));
    assert_eq!(answer(&replies[9]).0["records"].as_array().unwrap().len(), 1);
    assert_eq!(replies[10]["error"]["code"], -32601);

    // Every use is told, without values.
    for told in
        ["ran leak, with API_KEY from \"Stripe\"", "gave the one-time code of \"GitHub\"", "stopped, out of time"]
    {
        assert!(ran.err.contains(told), "{told}: {}", ran.err);
    }

    vault.ok(&["mcp", "revoke", "run", "leak"]);
    vault.ok(&["mcp", "revoke", "totp", "GitHub"]);
    assert!(tool(&vault, "run_operation", json!({ "name": "leak" })).1);
    assert!(tool(&vault, "totp_code", json!({ "record": "GitHub" })).1);
    vault.ok(&["mcp", "revoke", "all"]);
    assert_eq!(tool(&vault, "list_records", json!({})).0, json!({ "records": [] }));
}

#[test]
fn only_the_records_named_are_seen() {
    let vault = vault();
    vault.ok(&["mcp", "grant", "metadata", "Stripe"]);
    let records = tool(&vault, "list_records", json!({})).0;
    assert_eq!(records["records"].as_array().unwrap().len(), 1);
    assert_eq!(records["records"][0]["title"], "Stripe");
    vault.ok(&["mcp", "grant", "metadata", "--all"]);
    assert_eq!(tool(&vault, "list_records", json!({})).0["records"].as_array().unwrap().len(), 2);
    vault.ok(&["mcp", "revoke", "metadata", "--all"]);
    assert_eq!(tool(&vault, "list_records", json!({})).0, json!({ "records": [] }));
}

#[test]
fn a_grants_file_written_by_someone_else_grants_nothing() {
    let vault = vault();
    vault.ok(&["mcp", "grant", "metadata", "--all"]);
    let file = fs::read_dir(vault.path("state/mcp")).unwrap().next().unwrap().unwrap().path();
    fs::write(&file, r#"{"allMetadata":true}"#).unwrap();
    let (why, failed) = tool(&vault, "list_records", json!({}));
    assert!(failed && why.as_str().unwrap().contains("revoke all"), "{why}");
    assert!(vault.refused(&["mcp", "grant", "metadata", "Stripe"]).contains("changed"));
    vault.ok(&["mcp", "revoke", "all"]);
    assert_eq!(tool(&vault, "list_records", json!({})).0, json!({ "records": [] }));
}

#[test]
fn a_counter_based_code_cannot_be_granted() {
    let vault = vault();
    vault.typed(
        &format!("otpauth://hotp/x?secret={SEED}&counter=1\n"),
        &["add", "--template", "login", "--title", "Bank", "--set", "totp"],
    );
    assert!(vault.refused(&["mcp", "grant", "totp", "Bank"]).contains("counter-based"));
    let env = ["mcp", "grant", "run", "x", "--env", "CODE=passcloud://Bank/totp", "--", "true"];
    assert!(vault.refused(&env).contains("counter-based"));
}

#[test]
fn asks_for_the_master_password_with_askpass() {
    let vault = vault();
    let askpass = vault.path("askpass");
    script(&askpass, &format!("echo '{}'", MASTER.trim_end()));
    let output = Command::cargo_bin("passcloud")
        .unwrap()
        .env("PASSCLOUD_NO_KEYCHAIN", "1")
        .env("PASSCLOUD_STATE_DIR", vault.path("state"))
        .env("SSH_ASKPASS", &askpass)
        .arg("--vault-dir")
        .arg(vault.dir())
        .arg("mcp")
        .write_stdin("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply, json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
}
