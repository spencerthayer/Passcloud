//! Using records: searching, one-time codes, random values, the health check, websites and SSH.

use std::{io::ErrorKind, path::Path, process::Command};

use passcloud_app::{CLEAR_SECONDS, clipboard, load_usage, name, now_ms, record_use};
use passcloud_core::{
    Action, Characters, Display, Encoding, FieldValue, Item, SearchContext, Session, Surface, VaultStore, passphrase,
    password, pin, recovery_codes, token, uuid,
};
use serde_json::json;
use zeroize::Zeroizing;

use crate::{
    Outcome,
    args::{Deliver, Generate, RandomKind, TokenEncoding},
    commands::print,
    records::{self, plain, resolve, stored, table, template_name, today},
};

/// Gives a secret to the user: on the clipboard, or printed when asked.
pub fn deliver(secret: &str, to: &Deliver, what: &str) -> Outcome {
    deliver_for(secret, to, what, CLEAR_SECONDS)
}

/// [`deliver`], for a secret the clipboard should keep for less.
fn deliver_for(secret: &str, to: &Deliver, what: &str, seconds: u64) -> Outcome {
    if to.print {
        return print(&format!("{secret}\n"));
    }
    clipboard::copy_for(secret, seconds)
        .map_err(|e| if e.contains("no clipboard") { "There is no clipboard here. Use --print.".into() } else { e })?;
    eprintln!("Copied {what}. It clears in {seconds} seconds.");
    Ok(())
}

/// Notes a use for ranking and for finding unused secrets. Failing to is no reason to fail the command.
pub fn used(folder: &Path, session: &Session, item: &Item, field: Option<&str>, action: Action) {
    if let Err(problem) = record_use(folder, session, item, field, action, now_ms()) {
        eprintln!("{problem}");
    }
}

/// Saves what reading a value moved on: a counter-based code is spent once read.
pub fn spend(dir: &VaultStore, session: &mut Session, moved: Option<Item>) -> Outcome {
    if let Some(item) = moved {
        dir.save(session, item, now_ms())?;
    }
    Ok(())
}

/// One field of a saved record.
pub fn get_field(
    dir: &VaultStore,
    folder: &Path,
    session: &mut Session,
    item: Item,
    wanted: &str,
    to: &Deliver,
) -> Outcome {
    let (def, part) = records::field(session, &item, wanted)?;
    let taken = records::read(session, &item, &def, part.as_deref())?;
    let action = if part.is_none() && def.display() == Display::Otp { Action::CopyCode } else { Action::Copy };
    used(folder, session, &item, Some(&def.id), action);
    spend(dir, session, taken.used)?;
    let what = format!("the {} of {}", part.unwrap_or_else(|| def.label.to_lowercase()), item.title);
    deliver_for(&taken.text, to, &what, lasting(taken.seconds_left))
}

/// A one-time code is not kept past the moment it stops working.
fn lasting(seconds_left: Option<u32>) -> u64 {
    seconds_left.map_or(CLEAR_SECONDS, |left| u64::from(left).min(CLEAR_SECONDS))
}

pub fn otp(
    dir: &VaultStore,
    folder: &Path,
    session: &mut Session,
    record: &str,
    field: Option<&str>,
    to: &Deliver,
) -> Outcome {
    let item = resolve(session, record)?.clone();
    let def = match field {
        Some(wanted) => records::field(session, &item, wanted)?.0,
        None => session
            .defs(&item)
            .into_iter()
            .find(|def| def.display() == Display::Otp && item.value(&def.id).is_some())
            .ok_or_else(|| format!("{} has no one-time code.", item.title))?,
    };
    if def.display() != Display::Otp {
        return Err(format!("{} is not a one-time code.", def.label).into());
    }
    let taken = records::read(session, &item, &def, None)?;
    used(folder, session, &item, Some(&def.id), Action::CopyCode);
    spend(dir, session, taken.used)?;
    deliver_for(&taken.text, to, &format!("the code of {}", item.title), lasting(taken.seconds_left))?;
    if let Some(seconds) = taken.seconds_left {
        eprintln!("The code is good for {seconds} seconds.");
    }
    Ok(())
}

pub fn generate(options: &Generate) -> Outcome {
    let (value, what): (Zeroizing<String>, &str) = match options.kind {
        RandomKind::Password => {
            let characters = Characters {
                lowercase: !options.no_lowercase,
                uppercase: !options.no_uppercase,
                digits: !options.no_digits,
                symbols: !options.no_symbols,
                exclude: options.exclude.clone(),
            };
            (password(options.length.unwrap_or(20), &characters)?, "a new password")
        }
        RandomKind::Passphrase => {
            (passphrase(options.words, &options.separator, options.capitalize)?, "a new passphrase")
        }
        RandomKind::Pin => (pin(options.length.unwrap_or(6))?, "a new PIN"),
        RandomKind::Token => {
            let encoding = match options.encoding {
                TokenEncoding::Hex => Encoding::Hex,
                TokenEncoding::Base32 => Encoding::Base32,
                TokenEncoding::Base64 => Encoding::Base64Url,
            };
            (token(options.bits, encoding)?, "a new token")
        }
        RandomKind::Uuid => (Zeroizing::new(uuid()), "a new UUID"),
        RandomKind::RecoveryCodes => {
            let codes = recovery_codes(options.count, options.length.unwrap_or(10))?;
            let lines: Vec<&str> = codes.iter().map(|code| code.as_str()).collect();
            (Zeroizing::new(lines.join("\n")), "new recovery codes")
        }
    };
    deliver(&value, &options.to, what)
}

pub fn search(folder: &Path, session: &Session, query: &str, as_json: bool) -> Outcome {
    let directory = std::env::current_dir().ok();
    let context = SearchContext {
        surface: Surface::Terminal,
        now_ms: now_ms(),
        today: today(),
        vault: folder.file_name().and_then(|n| n.to_str()).unwrap_or_default(),
        directory: directory.as_deref().and_then(Path::to_str),
        ..SearchContext::default()
    };
    let hits = session.search(query, &context, &load_usage(folder, session));
    let found = hits.iter().filter_map(|hit| Some((hit, session.entry(&hit.item)?)));
    if as_json {
        let rows: Vec<_> = found
            .map(|(hit, item)| {
                json!({
                    "id": item.id.as_str(),
                    "title": item.title,
                    "template": item.schema,
                    "login": item.login(),
                    "action": hit.action.name(),
                    "field": hit.field,
                })
            })
            .collect();
        return print(&format!("{}\n", serde_json::to_string_pretty(&rows)?));
    }
    let rows: Vec<[String; 4]> = found
        .map(|(_, item)| {
            [item.title.clone(), item.login().to_owned(), template_name(session, item), item.id.to_string()]
        })
        .collect();
    if rows.is_empty() {
        eprintln!("No record matches.");
        return Ok(());
    }
    print(&table(&rows))
}

pub fn health(folder: &Path, session: &Session, as_json: bool) -> Outcome {
    let report = session.health(&session.policy(), &load_usage(folder, session).last_uses(), now_ms());
    let title = |id| session.entry(id).map_or_else(String::new, name);
    let severity = |finding: &passcloud_core::Finding| format!("{:?}", finding.severity).to_lowercase();
    if as_json {
        let findings: Vec<_> = report
            .findings
            .iter()
            .map(|finding| {
                json!({
                    "record": finding.record.as_str(),
                    "title": title(&finding.record),
                    "field": finding.field,
                    "kind": finding.kind.label(),
                    "severity": severity(finding),
                    "message": finding.message,
                })
            })
            .collect();
        let row = json!({ "score": report.score, "records": report.records, "findings": findings });
        return print(&format!("{}\n", serde_json::to_string_pretty(&row)?));
    }
    let rows: Vec<[String; 3]> = report
        .findings
        .iter()
        .map(|finding| [severity(finding), title(&finding.record), finding.message.clone()])
        .collect();
    print(&format!("Score {} of 100, {} records.\n{}", report.score, report.records, table(&rows)))
}

/// A record's first web address, as something a browser can open.
fn website(session: &Session, item: &Item) -> Option<String> {
    let typed = session
        .defs(item)
        .into_iter()
        .filter(|def| matches!(def.kind.as_str(), "url" | "uri" | "domain") && !records::concealed(def))
        .find_map(|def| {
            let value = stored(item, &def.id)?;
            let first = value.as_array().map_or(Some(value), |all| all.first())?;
            Some(plain(first)).filter(|text| !text.trim().is_empty())
        })
        .or_else(|| item.site.clone())?;
    let url = if typed.contains("://") { typed } else { format!("https://{typed}") };
    let lower = url.to_ascii_lowercase();
    ((lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control()))
    .then_some(url)
}

pub fn open(folder: &Path, session: &Session, record: &str) -> Outcome {
    let item = resolve(session, record)?;
    let url = website(session, item).ok_or_else(|| format!("{} has no website.", item.title))?;
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let status = Command::new(program).arg(&url).status().map_err(|e| format!("Could not run {program}: {e}"))?;
    // Explorer reports failure when it has worked.
    if !status.success() && !cfg!(windows) {
        return Err(format!("Could not open {url}.").into());
    }
    used(folder, session, item, None, Action::OpenUrl);
    eprintln!("Opened {url}");
    Ok(())
}

pub fn related(session: &Session, record: &str) -> Outcome {
    let item = resolve(session, record)?;
    let defs = session.defs(item);
    let mut rows: Vec<[String; 4]> = Vec::new();
    let row = |side: &str, field: &str, other: &Item| {
        [side.to_owned(), field.to_owned(), other.title.clone(), other.id.to_string()]
    };
    for def in &defs {
        if let Some(FieldValue::Reference { to }) = item.value(&def.id) {
            rows.extend(to.iter().filter_map(|link| session.get(&link.item)).map(|other| row("to", &def.label, other)));
        }
    }
    for other in session.referrers(&item.id) {
        for def in session.defs(other) {
            if matches!(other.value(&def.id), Some(FieldValue::Reference { to }) if to.iter().any(|l| l.item == item.id))
            {
                rows.push(row("from", &def.label, other));
            }
        }
    }
    if rows.is_empty() {
        eprintln!("Nothing is linked to {}.", item.title);
        return Ok(());
    }
    print(&table(&rows))
}

fn linked<'a>(session: &'a Session, item: &Item, field: &str) -> Option<&'a Item> {
    match item.value(field) {
        Some(FieldValue::Reference { to }) => session.get(&to.first()?.item),
        _ => None,
    }
}

/// `user@host:port` of an SSH connection or a server, refusing what ssh would read as an option.
fn destination(session: &Session, item: &Item) -> Outcome<(String, Option<String>, Option<String>)> {
    let text = |field: &str| stored(item, field).map(plain).filter(|t| !t.is_empty());
    let host = text("host")
        .or_else(|| text("hostname"))
        .or_else(|| linked(session, item, "server").and_then(|server| stored(server, "hostname").map(plain)))
        .ok_or_else(|| format!("{} has no host.", item.title))?;
    let user = text("username");
    let port = text("port");
    let unsafe_part = |part: &str| part.starts_with('-') || part.chars().any(|c| c.is_whitespace() || c.is_control());
    if [Some(&host), user.as_ref(), port.as_ref()].into_iter().flatten().any(|part| unsafe_part(part)) {
        return Err(format!("The host, user or port of {} can't be used.", item.title).into());
    }
    Ok((host, user, port))
}

pub fn connect(folder: &Path, session: Session, record: &str) -> Outcome {
    let found = resolve(&session, record)?;
    // A server is reached through its first SSH connection, when it has one.
    let item =
        if found.schema == "server" { linked(&session, found, "ssh-connections").unwrap_or(found) } else { found };
    let (host, user, port) = destination(&session, item)?;
    let mut command = Command::new("ssh");
    if let Some(port) = port {
        command.args(["-p", &port]);
    }
    if let Some(user) = user {
        command.args(["-l", &user]);
    }
    if let Some(jump) = linked(&session, item, "jump-host") {
        let (host, user, port) = destination(&session, jump)?;
        let user = user.map(|u| format!("{u}@")).unwrap_or_default();
        let port = port.map(|p| format!(":{p}")).unwrap_or_default();
        command.args(["-J", &format!("{user}{host}{port}")]);
    }
    command.arg("--").arg(host);
    used(folder, &session, found, None, Action::Connect);
    // Locked before ssh takes over the terminal.
    drop(session);
    let status = command.status().map_err(|e| match e.kind() {
        ErrorKind::NotFound => "ssh is not installed.".into(),
        _ => format!("Could not run ssh: {e}"),
    })?;
    crate::refs::pass_on(status)
}
