use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use passcloud_core::{
    ImportReport, Item, Session, SiteConfig, V3Recipe, VaultDir, fingerprint, normalize_login, normalize_site,
    write_private,
};
use serde_json::json;

use crate::{
    Outcome,
    args::{Args, Command, RecipeArgs},
    clipboard,
    master::{self, confirm},
    tui,
};

pub fn run(args: Args) -> Outcome {
    let dir = match args.vault_dir {
        Some(path) => VaultDir::new(path),
        None => VaultDir::new(default_vault()?),
    };
    let stdin = args.master_stdin;
    let unlock = |creates: bool| -> Outcome<Session> {
        let session = dir.open(master::key(stdin, creates && !dir.exists())?)?;
        for id in session.unreadable() {
            eprintln!(
                "Skipped {}: it is damaged or from a newer version.",
                dir.path().join(format!("items/{id}.pc")).display()
            );
        }
        Ok(session)
    };
    let Some(command) = args.command else {
        if stdin {
            return Err("--master-stdin needs a command, such as get.".into());
        }
        return tui::run(dir, args.theme);
    };
    match command {
        Command::ClipboardHelper => clipboard::helper(),
        Command::Fingerprint => print(&format!("{}\n", fingerprint(&master::key(stdin, false)?))),
        Command::Get { site, login, print: to_stdout, recipe } => {
            get(&unlock(false)?, &site, login.as_deref(), to_stdout, &recipe)
        }
        Command::List { json } => list(&unlock(false)?, json),
        Command::Save { site, login, title, tags, recipe, yes } => {
            let mut session = unlock(true)?;
            let mut item = match pick(&session, &site, login.as_deref())? {
                Some(item) => item.clone(),
                None => Item::derived(V3Recipe::new(SiteConfig::new(&*site, login.unwrap_or_default()))),
            };
            if let Some(title) = title {
                item.title = title;
            }
            if !tags.is_empty() {
                item.tags = tags;
            }
            let before = item.recipe().cloned();
            if recipe.any() {
                let mut changed = before.clone().ok_or(KEPT)?;
                recipe.apply(&mut changed)?;
                item.set_recipe(changed);
            }
            if let (Some(before), Some(after)) = (before, item.recipe()) {
                let made = after.resolve(session.master(), this_year())?;
                let known = session.get(&item.id).is_some();
                if known && before.resolve(session.master(), this_year()).ok() != Some(made) {
                    let question = format!(
                        "This makes a different password for {}. Change it on the site too. Save?",
                        name(&item)
                    );
                    confirm(&question, yes, stdin)?;
                }
            }
            let name = name(&item);
            dir.save(&mut session, item, now_ms())?;
            eprintln!("Saved {name}.");
            Ok(())
        }
        Command::Remove { site, login, yes } => {
            let mut session = unlock(false)?;
            let item = pick(&session, &site, login.as_deref())?.ok_or_else(|| format!("{site} is not saved."))?;
            let warning = if item.is_kept() { " Its password cannot be made again." } else { "" };
            let (id, name) = (item.id.clone(), name(item));
            confirm(&format!("Delete {name}?{warning}"), yes, stdin)?;
            dir.remove(&mut session, &id, now_ms())?;
            eprintln!("Deleted {name}.");
            Ok(())
        }
        Command::Import { file } => {
            let text = fs::read_to_string(&file).map_err(|e| format!("Could not read {}: {e}", file.display()))?;
            let mut session = unlock(true)?;
            eprintln!("{}", describe(&dir.import(&mut session, &text, now_ms())?));
            Ok(())
        }
        Command::Export { file, yes } => {
            let session = unlock(false)?;
            if file.exists() {
                confirm(&format!("Replace {}?", file.display()), yes, stdin)?;
            }
            write_private(&file, session.export().as_bytes())?;
            eprintln!("Wrote {} accounts to {}.", session.items().len(), file.display());
            Ok(())
        }
    }
}

const KEPT: &str = "This password is kept, not made, so it has no recipe.";

fn get(session: &Session, site: &str, login: Option<&str>, to_stdout: bool, options: &RecipeArgs) -> Outcome {
    let saved = pick(session, site, login)?;
    let (name, secret) = match saved {
        Some(item) if !options.any() => {
            let value = item.password().ok_or("This account has no password.")?;
            (name(item), value.resolve(session.master(), this_year())?)
        }
        _ => {
            let mut recipe = match saved {
                Some(item) => item.recipe().ok_or(KEPT)?.clone(),
                None => V3Recipe::new(SiteConfig::new(site, login.unwrap_or_default())),
            };
            options.apply(&mut recipe)?;
            let secret = recipe.resolve(session.master(), this_year())?;
            if saved.is_none() {
                let base = if options.any() { "your settings" } else { "the default recipe" };
                eprintln!("{} is not saved. Used {base}.", normalize_site(site));
            }
            (saved.map_or_else(|| normalize_site(site), name), secret)
        }
    };
    if to_stdout {
        return print(&format!("{}\n", *secret));
    }
    clipboard::copy(&secret)
        .map_err(|e| if e.contains("no clipboard") { "There is no clipboard here. Use --print.".into() } else { e })?;
    eprintln!("Copied the password for {name}. It clears in {} seconds.", clipboard::CLEAR_SECONDS);
    Ok(())
}

/// The one saved account meant by a site and login, or `None`. Several is a question only the user can answer.
fn pick<'a>(session: &'a Session, site: &str, login: Option<&str>) -> Outcome<Option<&'a Item>> {
    match session.find(site, login)[..] {
        [] => Ok(None),
        [item] => Ok(Some(item)),
        ref several => {
            let logins: Vec<_> =
                several.iter().map(|i| if i.login().is_empty() { "\"\"" } else { i.login() }).collect();
            Err(format!("{site} has {} saved accounts. Add one of these: {}", several.len(), logins.join(", ")).into())
        }
    }
}

fn list(session: &Session, as_json: bool) -> Outcome {
    let items = session.items();
    if as_json {
        let rows: Vec<_> = items
            .iter()
            .map(|item| {
                json!({
                    "title": item.title,
                    "site": item.site,
                    "login": item.login(),
                    "kept": item.is_kept(),
                    "recipe": item.recipe(),
                    "tags": item.tags,
                    "favorite": item.favorite,
                })
            })
            .collect();
        return print(&format!("{}\n", serde_json::to_string_pretty(&rows)?));
    }
    if items.is_empty() {
        eprintln!("Nothing saved yet.");
        return Ok(());
    }
    let rows: Vec<[String; 4]> = items
        .iter()
        .map(|item| {
            let made = item.recipe().map_or("kept".into(), V3Recipe::summary);
            [item.title.clone(), item.login().to_owned(), made, item.tags.join(", ")]
        })
        .collect();
    let width = |column: usize| rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0);
    let widths = [width(0), width(1), width(2)];
    let mut text = String::new();
    for [title, login, made, tags] in &rows {
        let [a, b, c] = widths;
        text.push_str(format!("{title:a$}  {login:b$}  {made:c$}  {tags}").trim_end());
        text.push('\n');
    }
    print(&text)
}

/// Writes to standard output. A reader that stops early, like `head`, is not a problem.
fn print(text: &str) -> Outcome {
    match io::stdout().write_all(text.as_bytes()).and_then(|()| io::stdout().flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}

/// `GitHub (spencer)`.
pub fn name(item: &Item) -> String {
    match normalize_login(item.login()).as_str() {
        "" => item.title.clone(),
        login => format!("{} ({login})", item.title),
    }
}

pub fn describe(report: &ImportReport) -> String {
    let ImportReport { added, updated, unchanged, skipped } = report;
    let mut text = format!("Added {added}, updated {updated}, {unchanged} already up to date.");
    if !skipped.is_empty() {
        text += &format!(" Kept your own settings for {}.", skipped.join(", "));
    }
    text
}

fn default_vault() -> Outcome<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", "passcloud").ok_or("No home folder found. Use --vault-dir.")?;
    Ok(dirs.data_dir().join("default"))
}

pub fn this_year() -> i32 {
    jiff::Zoned::now().year().into()
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}
