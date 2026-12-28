//! `passcloud mcp`: a Model Context Protocol server on standard input and output. An agent asks for operations
//! the user granted; no response holds a stored secret.
//!
//! Every use is told on standard error, without any value.

use std::{
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE},
};
use passcloud_core::{Action, Display, FieldDef, Item, Session, Stamp, VaultStore};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::{
    Outcome,
    actions::used,
    grants::{self, Grants, Run},
    records::{self, folder_label, lookup},
};

/// Newest first.
const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// Bytes of one message.
const MAX_LINE: u64 = 1024 * 1024;
/// Bytes of each of a command's two outputs. More than this is not returned at all.
const MAX_OUTPUT: usize = 64 * 1024;
/// A secret shorter than this cannot be blanked without making nonsense of the output.
const SHORTEST_BLANKED: usize = 6;
const BLANK: &[u8] = b"[secret]";

struct Server<'a> {
    dir: &'a VaultStore,
    folder: &'a Path,
    session: Session,
    stamp: Stamp,
}

/// A problem with the request itself, as JSON-RPC numbers them.
struct Refused(i32, String);

/// Serves until standard input ends, or nothing has been asked for `idle`.
pub fn serve(dir: &VaultStore, folder: &Path, session: Session, idle: Option<Duration>) -> Outcome {
    let mut server = Server { dir, folder, session, stamp: dir.stamp() };
    let (send, receive) = mpsc::sync_channel::<Vec<u8>>(0);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let mut line = Vec::new();
            match (&mut input).take(MAX_LINE + 1).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if send.send(line).is_err() {
                        break;
                    }
                }
            }
        }
    });
    eprintln!("passcloud mcp: serving. Agents may do what `passcloud mcp grants` lists.");
    let mut output = io::stdout().lock();
    loop {
        let line = match idle {
            Some(idle) => match receive.recv_timeout(idle) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    eprintln!("passcloud mcp: locked after being idle.");
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match receive.recv() {
                Ok(line) => line,
                Err(_) => break,
            },
        };
        if line.len() as u64 > MAX_LINE {
            return Err("A message was larger than 1 MiB.".into());
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let Some(reply) = server.answer(&line) else { continue };
        match writeln!(output, "{reply}").and_then(|()| output.flush()) {
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => break,
            result => result?,
        }
    }
    Ok(())
}

impl Server<'_> {
    fn answer(&mut self, line: &[u8]) -> Option<Value> {
        let error = |id: Value, code: i32, message: &str| json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            return Some(error(Value::Null, -32700, "Not JSON."));
        };
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // An answer to nothing we asked is left alone.
            let answer = message.get("result").is_some() || message.get("error").is_some();
            return (!answer).then(|| error(Value::Null, -32600, "Not a request."));
        };
        // A notification gets no answer.
        let id = message.get("id")?.clone();
        Some(match self.method(method, &message["params"]) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(Refused(code, why)) => error(id, code, &why),
        })
    }

    fn method(&mut self, method: &str, params: &Value) -> Result<Value, Refused> {
        Ok(match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                json!({
                    "protocolVersion": PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]),
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "passcloud", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "A password vault that does things with secrets for you without showing them. \
                                     Only what the user granted with `passcloud mcp grant` is possible; ask them to \
                                     grant what is missing.",
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => {
                let name = params["name"].as_str().ok_or_else(|| Refused(-32602, "Name a tool.".into()))?;
                let done = self.call(name, &params["arguments"])?;
                let (text, failed) = match done {
                    Ok(value) => (value.to_string(), false),
                    Err(problem) => (problem.to_string(), true),
                };
                json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
            }
            _ => return Err(Refused(-32601, "No such method.".into())),
        })
    }

    fn call(&mut self, tool: &str, arguments: &Value) -> Result<Outcome<Value>, Refused> {
        let text = |name: &str| {
            arguments[name].as_str().ok_or_else(|| Refused(-32602, format!("{tool} needs the text `{name}`.")))
        };
        Ok(match tool {
            "list_records" => {
                let query = arguments["query"].as_str().unwrap_or_default();
                self.fresh().and_then(|grants| self.records(&grants, query))
            }
            "list_operations" => self.fresh().map(|grants| self.operations(&grants)),
            "run_operation" => {
                let name = text("name")?;
                self.fresh().and_then(|grants| self.run(&grants, name))
            }
            "totp_code" => {
                let record = text("record")?;
                self.fresh().and_then(|grants| self.totp(&grants, record))
            }
            _ => return Err(Refused(-32602, "No such tool.".into())),
        })
    }

    /// Takes in what was saved since, and the grants as they are now, so that a revoke counts at once.
    fn fresh(&mut self) -> Outcome<Grants> {
        let stamp = self.dir.stamp();
        if stamp != self.stamp {
            self.dir.reload(&mut self.session)?;
            self.stamp = stamp;
        }
        Grants::load(&self.session).inspect_err(|problem| eprintln!("passcloud mcp: {problem}"))
    }

    /// Records an agent may see, whose names hold every word of the query. Values are not searched, so that
    /// a search tells nothing about them.
    fn records(&self, grants: &Grants, query: &str) -> Outcome<Value> {
        let session = &self.session;
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let records: Vec<Value> = session
            .items()
            .into_iter()
            .filter(|item| item.kind == passcloud_core::ItemKind::Record && grants.sees(&item.id))
            .filter_map(|item| {
                let folder = item.folder.as_ref().map(|id| folder_label(session, id)).unwrap_or_default();
                let template = records::template_name(session, item);
                let mut names = vec![&item.title, &item.schema, &template, &folder];
                names.extend(item.aliases.iter().chain(&item.tags).chain(&item.site));
                let names: Vec<String> = names.into_iter().map(|name| name.to_lowercase()).collect();
                if !words.iter().all(|word| names.iter().any(|name| name.contains(word))) {
                    return None;
                }
                let fields: Vec<Value> = session
                    .defs(item)
                    .iter()
                    .filter(|def| !def.hidden && item.value(&def.id).is_some())
                    .map(|def| {
                        json!({ "id": def.id, "label": def.label, "type": def.kind, "secret": records::concealed(def) })
                    })
                    .collect();
                let operations: Vec<&String> = grants
                    .run
                    .iter()
                    .filter(|(_, run)| run.env.values().any(|source| source.record == item.id))
                    .map(|(name, _)| name)
                    .collect();
                Some(json!({
                    "id": item.id.as_str(),
                    "title": item.title,
                    "template": item.schema,
                    "site": item.site,
                    "aliases": item.aliases,
                    "tags": item.tags,
                    "folder": folder,
                    "fields": fields,
                    "totpCode": grants.totp.contains_key(&item.id),
                    "operations": operations,
                }))
            })
            .collect();
        eprintln!("passcloud mcp: listed {} records for the query {query:?}.", records.len());
        Ok(json!({ "records": records }))
    }

    fn operations(&self, grants: &Grants) -> Value {
        let operations: Vec<Value> = grants
            .run
            .iter()
            .map(|(name, run)| {
                let env: Map<String, Value> = run
                    .env
                    .iter()
                    .map(|(name, source)| (name.clone(), grants::reference(&self.session, source).into()))
                    .collect();
                json!({
                    "name": name,
                    "command": grants::line(run),
                    "folder": run.folder,
                    "env": env,
                    "returnsOutput": run.output,
                    "timeoutSeconds": run.timeout_seconds,
                })
            })
            .collect();
        let totp: Vec<Value> = grants
            .totp
            .keys()
            .map(|id| json!({ "record": id.as_str(), "title": grants::title(&self.session, id) }))
            .collect();
        eprintln!("passcloud mcp: listed the granted operations.");
        json!({ "operations": operations, "totp": totp })
    }

    fn totp(&self, grants: &Grants, record: &str) -> Outcome<Value> {
        let session = &self.session;
        // Only granted records are looked through, so that nothing is told about the others.
        let among: Vec<&Item> = session.items().into_iter().filter(|item| grants.totp.contains_key(&item.id)).collect();
        let item = lookup(session, record, among)?.ok_or_else(|| {
            eprintln!("passcloud mcp: refused a one-time code of {record:?}, which is not granted.");
            "No one-time code of that record is granted. The user grants one with `passcloud mcp grant totp`."
        })?;
        let (def, _) = records::field(session, item, &grants.totp[&item.id])?;
        let taken = records::read(session, item, &def, None)?;
        let seconds = taken.seconds_left.ok_or("Agents are not given counter-based codes.")?;
        used(self.folder, session, item, Some(&def.id), Action::CopyCode);
        eprintln!("passcloud mcp: gave the one-time code of {:?}.", item.title);
        Ok(json!({ "code": *taken.text, "secondsLeft": seconds }))
    }

    fn run(&self, grants: &Grants, name: &str) -> Outcome<Value> {
        let session = &self.session;
        let run = grants.run.get(name).ok_or_else(|| {
            eprintln!("passcloud mcp: refused to run {name:?}, which is not granted.");
            "No operation of that name is granted. The user grants one with `passcloud mcp grant run`."
        })?;
        let mut secrets: Vec<(&str, Zeroizing<String>)> = Vec::with_capacity(run.env.len());
        let mut sources: Vec<(&Item, FieldDef)> = Vec::with_capacity(run.env.len());
        for (variable, source) in &run.env {
            // A record in the trash is not used.
            let item = session
                .items()
                .into_iter()
                .find(|item| item.id == source.record)
                .ok_or_else(|| format!("A record that {name} uses is gone."))?;
            let (def, _) = records::field(session, item, &source.field)?;
            let taken = records::read(session, item, &def, source.part.as_deref())?;
            if def.display() == Display::Otp && source.part.is_none() && taken.seconds_left.is_none() {
                return Err("Agents' commands are not given counter-based codes.".into());
            }
            if taken.text.contains('\0') {
                return Err(format!("{variable} can't be set.").into());
            }
            secrets.push((variable, taken.text));
            sources.push((item, def));
        }
        let done = execute(run, &secrets)?;
        for (item, def) in &sources {
            used(self.folder, session, item, Some(&def.id), Action::Inject);
        }
        let from: Vec<String> = run
            .env
            .iter()
            .map(|(name, source)| format!("{name} from {:?}", grants::title(session, &source.record)))
            .collect();
        eprintln!(
            "passcloud mcp: ran {name}, with {}: {}.",
            from.join(", "),
            done.exit.map_or_else(|| "stopped, out of time".into(), |code| format!("exit {code}"))
        );
        Ok(done.report(run, &secrets))
    }
}

fn tools() -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            },
        })
    };
    json!([
        tool(
            "list_records",
            "Records the user lets you see: names, sites, tags and field names, never values. A query narrows \
             them by name, site, tag, folder or template.",
            json!({ "query": { "type": "string" } }),
            &[],
        ),
        tool("list_operations", "The commands and one-time codes the user granted.", json!({}), &[],),
        tool(
            "run_operation",
            "Run a granted command. Its secrets are put in its environment; you never see them. You cannot add \
             arguments.",
            json!({ "name": { "type": "string" } }),
            &["name"],
        ),
        tool(
            "totp_code",
            "The current one-time code of a record, if the user granted it. The setup secret is never given.",
            json!({ "record": { "type": "string", "description": "Title or ID" } }),
            &["record"],
        ),
    ])
}

struct Done {
    /// `None` when it ran out of time.
    exit: Option<i32>,
    /// Standard output and error, or `None` when they are not kept or did not end.
    output: Option<[Vec<u8>; 2]>,
}

/// Reads one output to its end, keeping no more than shows that it was too long.
fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut kept = Vec::new();
            if (&mut pipe).take(MAX_OUTPUT as u64 + 1).read_to_end(&mut kept).is_ok()
                && io::copy(&mut pipe, &mut io::sink()).is_ok()
            {
                let _ = send.send(kept);
            }
        });
    }
    receive
}

fn execute(run: &Run, secrets: &[(&str, Zeroizing<String>)]) -> Outcome<Done> {
    let piped = || if run.output { Stdio::piped() } else { Stdio::null() };
    let mut command = Command::new(PathBuf::from(&run.program));
    command
        .args(&run.arguments)
        .current_dir(&run.folder)
        .env_clear()
        .envs(&run.inherited)
        .envs(secrets.iter().map(|(name, value)| (name, value.as_str())))
        // Standard input carries the protocol, and standard output must carry nothing else.
        .stdin(Stdio::null())
        .stdout(piped())
        .stderr(piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| format!("Could not run {}: {e}", run.program))?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + Duration::from_secs(run.timeout_seconds);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            // What it started goes with it.
            #[cfg(unix)]
            let _ = Command::new("/bin/kill").args(["-s", "KILL", "--", &format!("-{}", child.id())]).status();
            let _ = child.kill();
            child.wait()?;
            break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let Some(status) = status else { return Ok(Done { exit: None, output: None }) };
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status).map(|signal| 128 + signal);
    #[cfg(not(unix))]
    let signal = None;
    // Something it left running may hold the pipes open.
    let wait = Duration::from_secs(2);
    let output = out.recv_timeout(wait).and_then(|out| Ok([out, err.recv_timeout(wait)?])).ok();
    Ok(Done { exit: Some(status.code().or(signal).unwrap_or(1)), output })
}

impl Done {
    fn report(self, run: &Run, secrets: &[(&str, Zeroizing<String>)]) -> Value {
        let Some(exit) = self.exit else { return json!({ "timedOut": true }) };
        let mut report = json!({ "exitCode": exit });
        let withheld = if !run.output {
            "not granted"
        } else if secrets.iter().any(|(_, secret)| secret.trim().len() < SHORTEST_BLANKED) {
            "withheld: a secret is too short to blank"
        } else {
            match &self.output {
                Some(output) if output.iter().all(|text| text.len() <= MAX_OUTPUT) => {
                    let forms = forms(secrets.iter().map(|(_, secret)| secret.as_str()));
                    for (name, text) in ["stdout", "stderr"].into_iter().zip(output) {
                        report[name] = String::from_utf8_lossy(&blank(text, &forms)).into();
                    }
                    "returned"
                }
                Some(_) => "withheld: longer than 64 KiB",
                None => "withheld: it did not end",
            }
        };
        report["output"] = withheld.into();
        report
    }
}

/// The ways a program plausibly prints a secret: as it is, line by line, and in common encodings. This is a
/// second guard; the first is that the user chose the command.
fn forms<'a>(secrets: impl Iterator<Item = &'a str>) -> Vec<Zeroizing<Vec<u8>>> {
    let mut forms: Vec<Zeroizing<Vec<u8>>> = Vec::new();
    let mut add = |form: &[u8]| {
        if form.len() >= SHORTEST_BLANKED {
            forms.push(Zeroizing::new(form.to_vec()));
        }
    };
    for secret in secrets {
        let secret = secret.trim();
        add(secret.as_bytes());
        for line in secret.lines() {
            add(line.trim().as_bytes());
        }
        let quoted = Zeroizing::new(Value::from(secret).to_string());
        add(&quoted.as_bytes()[1..quoted.len() - 1]);
        let hex = Zeroizing::new(secret.bytes().map(|b| format!("{b:02x}")).collect::<String>());
        add(hex.as_bytes());
        add(Zeroizing::new(hex.to_ascii_uppercase()).as_bytes());
        let percent = Zeroizing::new(
            secret
                .bytes()
                .map(|b| match b {
                    b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
                    b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
                    b => format!("%{b:02X}"),
                })
                .collect::<String>(),
        );
        add(percent.as_bytes());
        // Cut to whole groups of three bytes, the encoding is the same whatever follows, such as a newline.
        let whole = &secret.as_bytes()[..secret.len() - secret.len() % 3];
        for engine in [&STANDARD, &URL_SAFE] {
            for bytes in [secret.as_bytes(), whole] {
                let encoded = Zeroizing::new(engine.encode(bytes));
                let encoded = encoded.trim_end_matches('=').as_bytes();
                add(encoded);
                // `base64` breaks long output into lines.
                encoded.chunks(76).for_each(&mut add);
            }
        }
    }
    // Longest first, so that no part of a longer form is left behind.
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    forms
}

fn blank(text: &[u8], forms: &[Zeroizing<Vec<u8>>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        match forms.iter().find(|form| text[at..].starts_with(form)) {
            Some(form) => {
                out.extend_from_slice(BLANK);
                at += form.len();
            }
            None => {
                out.push(text[at]);
                at += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_a_secret_however_it_is_printed() {
        let secret = "s3cr3t/pass word+1\"x";
        let forms = forms([secret].into_iter());
        let printed = [
            secret.to_owned(),
            STANDARD.encode(secret),
            STANDARD.encode(format!("{secret}\n")),
            serde_json::to_string(secret).unwrap(),
        ];
        for printed in printed {
            let left = String::from_utf8(blank(printed.as_bytes(), &forms)).unwrap();
            assert!(left.starts_with("[secret]") || left.starts_with("\"[secret]"), "{printed} -> {left}");
            assert!(left.len() <= "[secret]".len() + 8, "{left}");
        }
    }
}
