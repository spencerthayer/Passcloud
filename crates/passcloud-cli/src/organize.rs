//! Templates, folders and tags.

use std::{collections::BTreeMap, path::Path};

use passcloud_app::now_ms;
use passcloud_core::{Id, Item, ItemKind, Session, VaultStore, builtin, export_schema, parse_schema, read_backup};

use crate::{
    Outcome,
    commands::print,
    master::confirm,
    records::{concealed, folder_label, resolve, table},
};

pub fn template_list(session: &Session) -> Outcome {
    let rows: Vec<[String; 3]> = session
        .schemas()
        .into_iter()
        .map(|schema| [schema.id.clone(), schema.name.clone(), schema.group.clone()])
        .collect();
    print(&table(&rows))
}

fn schema<'a>(session: &'a Session, id: &str) -> Outcome<&'a passcloud_core::Schema> {
    session.schema(id).ok_or_else(|| format!("There is no template {id}. `passcloud templates` lists them.").into())
}

pub fn template_show(session: &Session, id: &str) -> Outcome {
    let schema = schema(session, id)?;
    let rows: Vec<[String; 4]> = schema
        .fields
        .iter()
        .map(|def| {
            let marks = [
                (def.required, "required"),
                (concealed(def), "secret"),
                (def.repeated, "several"),
                (def.formula.is_some(), "computed"),
            ];
            let marks: Vec<&str> = marks.into_iter().filter(|(on, _)| *on).map(|(_, mark)| mark).collect();
            [def.id.clone(), def.label.clone(), def.kind.clone(), marks.join(", ")]
        })
        .collect();
    print(&format!("{} ({})\n{}", schema.name, schema.id, table(&rows)))
}

pub fn template_export(session: &Session, id: &str) -> Outcome {
    print(&format!("{}\n", export_schema(schema(session, id)?)))
}

pub fn template_add(dir: &VaultStore, session: &mut Session, file: &Path) -> Outcome {
    let mut schema = parse_schema(&read_backup(file)?)?;
    if builtin(&schema.id).is_some() {
        return Err(format!("{} is a built-in template. Give yours another ID.", schema.id).into());
    }
    let known = session.schema_item(&schema.id).cloned();
    if let Some(version) = known.as_ref().and_then(|item| item.definition.as_ref()).map(|d| d.version) {
        schema.version = schema.version.max(version.saturating_add(1));
    }
    let mut item = known.unwrap_or_else(|| Item::of_kind(ItemKind::Schema, ""));
    item.title.clone_from(&schema.name);
    let added = schema.name.clone();
    item.definition = Some(Box::new(schema));
    dir.save(session, item, now_ms())?;
    eprintln!("Saved the {added} template.");
    Ok(())
}

pub fn template_remove(dir: &VaultStore, session: &mut Session, id: &str) -> Outcome {
    let item = session.schema_item(id).ok_or_else(|| format!("You have no template {id} of your own."))?;
    let (item, gone) = (item.id.clone(), item.title.clone());
    dir.trash(session, &item, now_ms())?;
    eprintln!("Moved the {gone} template to the trash. Its records stay.");
    Ok(())
}

/// A folder by ID, by its path such as `Work / Servers`, or by a name only one has.
pub fn folder(session: &Session, wanted: &str) -> Outcome<Id> {
    let folders = session.folders();
    let parts = |path: &str| path.split('/').map(|p| p.trim().to_lowercase()).collect::<Vec<_>>().join("/");
    let exact: Vec<&&Item> = folders
        .iter()
        .filter(|f| f.id.as_str() == wanted || parts(&folder_label(session, &f.id)) == parts(wanted))
        .collect();
    let found = if exact.is_empty() {
        folders.iter().filter(|f| f.title.eq_ignore_ascii_case(wanted)).collect()
    } else {
        exact
    };
    match found[..] {
        [one] => Ok(one.id.clone()),
        [] => Err(format!("There is no folder {wanted}.").into()),
        _ => Err(format!("Several folders match {wanted}. Give the whole path, such as Work/{wanted}.").into()),
    }
}

pub fn folder_list(session: &Session) -> Outcome {
    let mut paths: Vec<String> = session.folders().iter().map(|f| folder_label(session, &f.id)).collect();
    paths.sort_by_key(|path| path.to_lowercase());
    print(&paths.iter().map(|path| format!("{path}\n")).collect::<String>())
}

pub fn folder_new(dir: &VaultStore, session: &mut Session, name: &str, parent: Option<&str>) -> Outcome {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the folder a name.".into());
    }
    let mut item = Item::of_kind(ItemKind::Folder, name);
    item.folder = parent.map(|p| folder(session, p)).transpose()?;
    dir.save(session, item, now_ms())?;
    eprintln!("Made the folder {name}.");
    Ok(())
}

pub fn folder_rename(dir: &VaultStore, session: &mut Session, wanted: &str, name: &str) -> Outcome {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the folder a name.".into());
    }
    let id = folder(session, wanted)?;
    let mut item = session.entry(&id).ok_or("That folder is gone.")?.clone();
    item.title = name.to_owned();
    dir.save(session, item, now_ms())?;
    eprintln!("Renamed the folder to {name}.");
    Ok(())
}

pub fn folder_remove(dir: &VaultStore, session: &mut Session, wanted: &str, yes: bool, stdin: bool) -> Outcome {
    let id = folder(session, wanted)?;
    let gone = session.entry(&id).ok_or("That folder is gone.")?;
    let (parent, name) = (gone.folder.clone(), gone.title.clone());
    confirm(&format!("Delete the folder {name}? What is in it moves up."), yes, stdin)?;
    let inside: Vec<Item> = session
        .items()
        .into_iter()
        .chain(session.trashed())
        .chain(session.folders())
        .filter(|item| item.folder.as_ref() == Some(&id))
        .cloned()
        .collect();
    for mut item in inside {
        item.folder.clone_from(&parent);
        dir.save(session, item, now_ms())?;
    }
    dir.remove(session, &id, now_ms())?;
    eprintln!("Deleted the folder {name}.");
    Ok(())
}

/// Tags as typed, without `#`, blanks or repeats.
pub fn tags(typed: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for tag in typed.iter().map(|t| t.trim().trim_start_matches('#')).filter(|t| !t.is_empty()) {
        if !all.iter().any(|have| have.eq_ignore_ascii_case(tag)) {
            all.push(tag.to_owned());
        }
    }
    all
}

pub fn tag_list(session: &Session) -> Outcome {
    let mut counts = BTreeMap::new();
    for tag in session.items().into_iter().flat_map(|item| &item.tags) {
        *counts.entry(tag.as_str()).or_insert(0usize) += 1;
    }
    let rows: Vec<[String; 2]> = counts.into_iter().map(|(tag, n)| [tag.to_owned(), n.to_string()]).collect();
    print(&table(&rows))
}

pub fn tag_change(dir: &VaultStore, session: &mut Session, record: &str, typed: &[String], add: bool) -> Outcome {
    let mut item = resolve(session, record)?.clone();
    let typed = tags(typed);
    if add {
        item.tags.extend(typed);
        item.tags = tags(&item.tags);
    } else {
        item.tags.retain(|have| !typed.iter().any(|tag| tag.eq_ignore_ascii_case(have)));
    }
    let (saved, now) = (item.title.clone(), item.tags.join(", "));
    dir.save(session, item, now_ms())?;
    eprintln!("Tags of {saved}: {now}");
    Ok(())
}
