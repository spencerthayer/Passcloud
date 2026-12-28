//! `passcloud attach`: files on records.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use passcloud_app::{media_type, name, now_ms};
use passcloud_core::{Attachment, FieldDef, FieldValue, Id, Item, Session, Storage, VaultStore, write_private};
use serde_json::{Value, json};

use crate::{
    Outcome,
    args::AttachAction,
    commands::print,
    master::confirm,
    records::{self, resolve, stored, table},
};

pub fn run(dir: &VaultStore, session: &mut Session, action: AttachAction, stdin: bool) -> Outcome {
    match action {
        AttachAction::Add { record, file, field, name, media_type } => {
            add(dir, session, &record, &file, field.as_deref(), name, media_type)
        }
        AttachAction::List { record, json } => list(session, record.as_deref(), json),
        AttachAction::Get { record, file, output, print, yes } => {
            get(session, &record, file.as_deref(), output, print, yes)
        }
        AttachAction::Remove { record, file, yes } => remove(dir, session, &record, file.as_deref(), yes, stdin),
    }
}

fn holds_files(def: &FieldDef) -> bool {
    def.field_type().group == "Files" && matches!(def.storage(), Storage::Object | Storage::List)
}

fn holds_several(def: &FieldDef) -> bool {
    def.repeated || def.storage() == Storage::List
}

/// The field a file goes in: the one named, else one for several files, else an empty one for a file, else
/// a new "Attachments" field of this record.
fn field_for(session: &Session, item: &mut Item, wanted: Option<&str>) -> Outcome<FieldDef> {
    if let Some(wanted) = wanted {
        let (def, part) = records::field(session, item, wanted)?;
        if part.is_some() || !holds_files(&def) {
            return Err(format!("{} does not hold files.", def.label).into());
        }
        return Ok(def);
    }
    let defs = session.defs(item);
    let files = || defs.iter().filter(|def| holds_files(def));
    let free = files().find(|def| holds_several(def)).or_else(|| files().find(|def| item.value(&def.id).is_none()));
    if let Some(def) = free {
        return Ok(def.clone());
    }
    let id = ["attachments", "files", "attached-files"]
        .into_iter()
        .find(|id| !defs.iter().any(|def| def.id == *id))
        .ok_or("Name a field with --field.")?;
    let def = FieldDef::new(id, "Attachments", "multiple-files");
    item.custom.push(def.clone());
    Ok(def)
}

#[allow(clippy::too_many_arguments)]
fn add(
    dir: &VaultStore,
    session: &mut Session,
    record: &str,
    path: &Path,
    field: Option<&str>,
    given: Option<String>,
    kind: Option<String>,
) -> Outcome {
    let mut item = resolve(session, record)?.clone();
    let unreadable = |e: io::Error| format!("Could not read {}: {e}", path.display());
    let mut file = fs::File::open(path).map_err(unreadable)?;
    let size = file.metadata().map_err(unreadable)?;
    if !size.is_file() {
        return Err(format!("{} is not a file.", path.display()).into());
    }
    let size = size.len();
    let file_name = match given {
        Some(name) => name,
        None => path.file_name().ok_or("Name the file with --name.")?.to_string_lossy().into_owned(),
    };
    let def = field_for(session, &mut item, field)?;
    let kind = kind.unwrap_or_else(|| media_type(&file_name).into());
    let added = dir.add_attachment_from(session, &mut file, size, &file_name, &kind, now_ms())?;

    // A file of the same name, or in a field for one, is replaced; the record's history keeps it.
    let held = stored(&item, &def.id).map(Attachment::all_in).unwrap_or_default();
    let old = held.iter().find(|old| !holds_several(&def) || old.name == added.name);
    let replaced = old.is_some();
    let added = match old {
        Some(old) => added.revising(old),
        None => added,
    };
    let value = if holds_several(&def) {
        let mut all: Vec<Value> = held.iter().filter(|old| old.series != added.series).map(Attachment::value).collect();
        all.push(added.value());
        Value::Array(all)
    } else {
        added.value()
    };
    item.set_value(&def.id, Some(FieldValue::stored(value)));
    let title = name(&item);
    let problems = session.problems(&item, records::today());
    let saved = match problems.iter().find(|problem| problem.field == def.id) {
        Some(problem) => Err(problem.message.clone().into()),
        None => dir.save(session, item, now_ms()).map_err(Box::<dyn std::error::Error>::from),
    };
    if saved.is_err() {
        let _ = dir.remove_attachment(session, &added);
    }
    saved?;
    if replaced {
        eprintln!("Replaced {} on {title}. The earlier one stays in its history.", added.file_name());
    } else {
        eprintln!("Attached {} to {title}.", added.file_name());
    }
    print(&format!("{}\n", added.id))
}

fn list(session: &Session, record: Option<&str>, as_json: bool) -> Outcome {
    let only = record.map(|record| resolve(session, record).map(|item| item.id.clone())).transpose()?;
    let attached = session.attachments();
    let mut all: Vec<(&Item, &str, &Attachment)> = Vec::new();
    for item in session.items() {
        if only.as_ref().is_none_or(|only| item.id == *only) {
            let own = attached.iter().filter(|a| a.item == item.id);
            all.extend(own.map(|a| (item, a.field.as_str(), &a.attachment)));
        }
    }
    if as_json {
        let all: Vec<Value> = all
            .iter()
            .map(|(item, field, file)| {
                json!({
                    "record": item.id, "title": item.title, "field": field, "id": file.id,
                    "name": file.file_name(), "type": file.media_type, "size": file.size, "added": file.added,
                })
            })
            .collect();
        return print(&format!("{}\n", Value::Array(all)));
    }
    let rows: Vec<[String; 4]> = all
        .iter()
        .map(|(item, _, file)| [name(item), file.file_name(), file.size.to_string(), file.id.to_string()])
        .collect();
    print(&table(&rows))
}

/// The one file of a record meant by a name or ID; with one file, none is needed.
fn pick(session: &Session, item: &Item, wanted: Option<&str>) -> Outcome<(String, Attachment)> {
    let id: Option<Id> = wanted.and_then(|wanted| wanted.parse().ok());
    let mut found: Vec<_> = session
        .attachments()
        .into_iter()
        .filter(|a| a.item == item.id)
        .filter(|a| {
            wanted.is_none_or(|wanted| id.as_ref() == Some(&a.attachment.id) || a.attachment.file_name() == wanted)
        })
        .collect();
    match found.len() {
        1 => {
            let one = found.remove(0);
            Ok((one.field, one.attachment))
        }
        0 => Err(match wanted {
            Some(wanted) => format!("{} has no file {wanted}.", item.title),
            None => format!("{} has no files.", item.title),
        }
        .into()),
        _ => {
            let mut message = format!("{} has several such files. Name one by its ID:", item.title);
            for a in &found {
                message.push_str(&format!("\n  {}  {}", a.attachment.id, a.attachment.file_name()));
            }
            Err(message.into())
        }
    }
}

fn get(
    session: &Session,
    record: &str,
    wanted: Option<&str>,
    output: Option<PathBuf>,
    to_stdout: bool,
    yes: bool,
) -> Outcome {
    let item = resolve(session, record)?;
    let (_, file) = pick(session, item, wanted)?;
    let content = session.read_attachment(&file)?;
    if to_stdout {
        return match io::stdout().write_all(&content).and_then(|()| io::stdout().flush()) {
            Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.into()),
            _ => Ok(()),
        };
    }
    let path = match output {
        Some(path) if path.is_dir() => path.join(file.file_name()),
        Some(path) => path,
        None => PathBuf::from(file.file_name()),
    };
    if !yes && path.symlink_metadata().is_ok() {
        return Err(format!("{} exists. Add --yes to replace it.", path.display()).into());
    }
    write_private(&path, &content)?;
    eprintln!("Wrote {}. It is not encrypted.", path.display());
    Ok(())
}

/// The value without one file, wherever in it that is; `None` when nothing is left.
fn without(value: &Value, id: &Id) -> Option<Value> {
    if Attachment::from_value(value).is_some_and(|file| file.id == *id) {
        return None;
    }
    Some(match value {
        Value::Array(all) => {
            let left: Vec<Value> = all.iter().filter_map(|value| without(value, id)).collect();
            if left.is_empty() && !all.is_empty() {
                return None;
            }
            Value::Array(left)
        }
        Value::Object(all) => {
            Value::Object(all.iter().filter_map(|(key, value)| Some((key.clone(), without(value, id)?))).collect())
        }
        other => other.clone(),
    })
}

fn remove(
    dir: &VaultStore,
    session: &mut Session,
    record: &str,
    wanted: Option<&str>,
    yes: bool,
    stdin: bool,
) -> Outcome {
    let mut item = resolve(session, record)?.clone();
    let (field, file) = pick(session, &item, wanted)?;
    let (file_name, title) = (file.file_name(), name(&item));
    confirm(&format!("Take {file_name} off {title}?"), yes, stdin)?;
    let left = stored(&item, &field).and_then(|value| without(value, &file.id));
    item.set_value(&field, left.map(FieldValue::stored));
    dir.save(session, item, now_ms())?;
    eprintln!("Took {file_name} off {title}. Its history still holds it.");
    Ok(())
}
