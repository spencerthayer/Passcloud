use std::io::{self, Write};

use clap::ValueEnum;
use passcloud_app::{MIN_MASTER, clipboard, default_vault, describe, name, now_ms, system_keeper, this_year, vault_at};
use passcloud_core::{
    Credentials, Error, Header, Item, Memory, ProfileFile, RecoverySecret, SecurityMode, Session, SiteConfig,
    SiteRecipe, Source, VaultStore, read_backup, write_private,
};
use serde_json::json;

use crate::{
    Outcome,
    args::{Args, Command, RecipeArgs, SettingName, Switch},
    master::{Secrets, Typed, confirm},
    tui,
};

pub fn run(args: Args) -> Outcome {
    let folder = match args.vault_dir {
        Some(path) => path,
        None => default_vault().ok_or("No home folder found. Use --vault-dir.")?,
    };
    let dir = vault_at(&folder);
    let stdin = args.master_stdin;
    let secrets = Secrets { stdin, recovery_file: args.recovery_secret_file.as_deref() };
    let Some(command) = args.command else {
        if stdin {
            return Err("--master-stdin needs a command, such as get.".into());
        }
        return tui::run(dir, args.theme);
    };
    match command {
        Command::ClipboardHelper => clipboard::helper(),
        Command::Init { high_security, ask_for_secret, memory, from } => {
            if dir.exists() {
                return Err(passcloud_core::Error::VaultExists.into());
            }
            // Making another one here would write over the copy this device kept.
            if dir.remembered() {
                return Err(REMEMBERED.into());
            }
            let source = match &from {
                Some(path) => Some(Source::parse(&read_backup(path)?)?),
                None => None,
            };
            let setup = match &source {
                Some(source) => source.setup(),
                None => {
                    let mode = if high_security { SecurityMode::HighSecurity } else { SecurityMode::Standard };
                    ProfileFile::new(mode, memory.unwrap_or_default())
                }
            };
            let mode = setup.profile.security_mode;
            if ask_for_secret && mode == SecurityMode::Standard {
                return Err(NO_SECRET.into());
            }
            // A backup proves the password right. A new vault and a profile file cannot.
            let shortest = if source.is_none() { MIN_MASTER } else { 0 };
            let master = secrets.master(!matches!(source, Some(Source::Backup(_))), shortest)?;
            let recovery = match mode {
                SecurityMode::HighSecurity if source.is_none() => Some(secrets.new_recovery()?),
                _ => secrets.recovery(mode)?,
            };
            let typed = Typed { master, recovery };
            let keys = typed.keys(&secrets, &setup)?;
            let restored = source.is_some();
            let mut session = match source {
                Some(source) => Session::restore(source, keys)?,
                None => Session::create_with(keys, &setup)?,
            };
            if restored || ask_for_secret {
                let mut settings = session.settings();
                // Whoever restores has the file already.
                settings.profile_saved |= restored;
                settings.ask_for_secret |= ask_for_secret;
                session.set_settings(settings, now_ms())?;
            }
            dir.create(&mut session)?;
            keep(&session, typed.recovery.as_ref());
            eprintln!("Made a vault with {} accounts in {}.", session.items().len(), dir.location());
            eprintln!("Keep your profile with your backups: passcloud profile > passcloud-profile.json");
            Ok(())
        }
        Command::Profile => {
            let mut session = unlock(&dir, &secrets)?.0;
            saved_elsewhere(&dir, &mut session)?;
            print(&session.profile_file().to_json())
        }
        Command::Settings { name: setting, value } => {
            let (mut session, typed) = unlock(&dir, &secrets)?;
            let high = session.header().profile.security_mode == SecurityMode::HighSecurity;
            let mut settings = session.settings();
            let (Some(setting), Some(value)) = (setting, value) else {
                let mut text = String::new();
                for setting in SettingName::value_variants() {
                    if *setting == SettingName::AskForSecret && !high {
                        continue;
                    }
                    let value = if *setting.of(&mut settings) { "on" } else { "off" };
                    let name = setting.to_possible_value().expect("none are skipped");
                    text.push_str(&format!("{:<18}  {value}\n", name.get_name()));
                }
                return print(&text);
            };
            if setting == SettingName::AskForSecret && !high {
                return Err(NO_SECRET.into());
            }
            dir.save_settings(&mut session, |settings| *setting.of(settings) = value == Switch::On, now_ms())?;
            keep(&session, typed.recovery.as_ref().filter(|_| secrets.recovery_file.is_none()));
            eprintln!("Saved the setting.");
            Ok(())
        }
        Command::Rekey { memory } => {
            let (mut session, typed) = unlock(&dir, &secrets)?;
            let memory = match memory {
                Some(memory) => memory,
                None => session.header().kdf.memory().unwrap_or(Memory::default()),
            };
            dir.rekey(&mut session, &typed.master, typed.recovery.as_ref(), memory)?;
            eprintln!("Locked the vault again with {} MiB. Your passwords are the same.", memory.mib());
            Ok(())
        }
        Command::Fingerprint => {
            let setup = header(&dir)?.setup();
            let master = secrets.master(false, 0)?;
            let recovery = match kept(&secrets, &setup) {
                Some(secret) => Some(secret),
                None => secrets.recovery(setup.profile.security_mode)?,
            };
            let keys = Typed { master, recovery }.keys(&secrets, &setup)?;
            // At the terminal it has been shown already.
            if stdin { print(&format!("{}\n", keys.fingerprint())) } else { Ok(()) }
        }
        Command::Get { site, login, print: to_stdout, recipe } => {
            get(&unlock(&dir, &secrets)?.0, &site, login.as_deref(), to_stdout, &recipe)
        }
        Command::List { json } => list(&unlock(&dir, &secrets)?.0, json),
        Command::Save { site, login, title, tags, recipe, yes } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let mut item = match pick(&session, &site, login.as_deref())? {
                Some(item) => item.clone(),
                None => Item::derived(session.recipe(SiteConfig::new(&*site, login.unwrap_or_default()))),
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
                let made = after.resolve(session.root(), this_year())?;
                let known = session.get(&item.id).is_some();
                if known && before.resolve(session.root(), this_year()).ok() != Some(made) {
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
            let mut session = unlock(&dir, &secrets)?.0;
            let item = pick(&session, &site, login.as_deref())?.ok_or_else(|| format!("{site} is not saved."))?;
            let warning = if item.is_kept() { " Its password cannot be made again." } else { "" };
            let (id, name) = (item.id.clone(), name(item));
            confirm(&format!("Delete {name}?{warning}"), yes, stdin)?;
            dir.remove(&mut session, &id, now_ms())?;
            eprintln!("Deleted {name}.");
            Ok(())
        }
        Command::Import { file } => {
            let text = read_backup(&file)?;
            let (mut session, typed) = unlock(&dir, &secrets)?;
            let credentials = Some(Credentials { master: &typed.master, secret: typed.recovery.as_ref() });
            eprintln!("{}", describe(&dir.import(&mut session, &text, now_ms(), credentials)?));
            Ok(())
        }
        Command::Export { file, yes } => {
            let mut session = unlock(&dir, &secrets)?.0;
            if file.exists() {
                confirm(&format!("Replace {}?", file.display()), yes, stdin)?;
            }
            write_private(&file, session.export().as_bytes())?;
            eprintln!("Wrote {} accounts to {}.", session.items().len(), file.display());
            saved_elsewhere(&dir, &mut session)
        }
    }
}

fn header(dir: &VaultStore) -> Outcome<Header> {
    match dir.header()? {
        Some(header) => Ok(header),
        None if dir.remembered() => Err(REMEMBERED.into()),
        None => Err("There is no vault here yet. Run `passcloud init` first.".into()),
    }
}

/// The recovery secret this device kept, unless a file was named.
fn kept(secrets: &Secrets, setup: &ProfileFile) -> Option<RecoverySecret> {
    if setup.profile.security_mode == SecurityMode::Standard || secrets.recovery_file.is_some() {
        return None;
    }
    system_keeper().load(&setup.profile.profile_id)
}

/// Keeps the recovery secret on this device, or forgets it where the vault says to ask every time.
fn keep(session: &Session, typed: Option<&RecoverySecret>) {
    let profile = &session.header().profile;
    if profile.security_mode == SecurityMode::Standard {
        return;
    }
    if session.settings().ask_for_secret {
        system_keeper().forget(&profile.profile_id);
    } else if let Some(secret) = typed
        && let Err(problem) = system_keeper().save(&profile.profile_id, secret)
    {
        eprintln!("{problem}");
    }
}

/// Opens the vault, asking for what it needs, and says what the user should know about it.
fn unlock(dir: &VaultStore, secrets: &Secrets) -> Outcome<(Session, Typed)> {
    let setup = header(dir)?.setup();
    let mode = setup.profile.security_mode;
    let master = secrets.master(false, 0)?;
    let kept = kept(secrets, &setup);
    let mut used_kept = kept.is_some();
    let recovery = match kept {
        Some(secret) => Some(secret),
        None => secrets.recovery(mode)?,
    };
    let mut typed = Typed { master, recovery };
    let mut session = match dir.open(typed.keys(secrets, &setup)?) {
        Err(Error::WrongMaster) if used_kept => {
            eprintln!(
                "The vault did not open with the recovery secret kept on this device: it, or the master \
                 password, is wrong. Type the recovery secret."
            );
            used_kept = false;
            typed.recovery = secrets.recovery(mode)?;
            dir.open(typed.keys(secrets, &setup)?)?
        }
        session => session?,
    };
    for id in session.unreadable() {
        eprintln!("Skipped {}/items/{id}.pc: it is damaged or from a newer version.", dir.location());
    }
    if session.take_restored() > 0 {
        eprintln!("An older copy of the vault had replaced newer changes. Passcloud kept the newer ones.");
    }
    let new = !used_kept && secrets.recovery_file.is_none();
    keep(&session, typed.recovery.as_ref().filter(|_| new));
    Ok((session, typed))
}

/// Notes that a profile file or backup was saved somewhere, so that the apps stop asking for it.
fn saved_elsewhere(dir: &VaultStore, session: &mut Session) -> Outcome {
    if !session.settings().profile_saved {
        dir.save_settings(session, |settings| settings.profile_saved = true, now_ms())?;
    }
    Ok(())
}

const KEPT: &str = "This password is kept, not made, so it has no recipe.";
const NO_SECRET: &str = "Only a High Security vault has a recovery secret.";
const REMEMBERED: &str = "The vault that was here is gone, and this device kept a copy. Run `passcloud` to bring \
                          it back or to start over.";

fn get(session: &Session, site: &str, login: Option<&str>, to_stdout: bool, options: &RecipeArgs) -> Outcome {
    let saved = pick(session, site, login)?;
    let (name, secret) = match saved {
        Some(item) if !options.any() => {
            let value = item.password().ok_or("This account has no password.")?;
            (name(item), value.resolve(session.root(), this_year())?)
        }
        _ => {
            let mut recipe = match saved {
                Some(item) => item.recipe().ok_or(KEPT)?.clone(),
                None => session.recipe(SiteConfig::new(site, login.unwrap_or_default())),
            };
            options.apply(&mut recipe)?;
            let secret = recipe.resolve(session.root(), this_year())?;
            if saved.is_none() {
                let base = if options.any() { "your settings" } else { "the default recipe" };
                eprintln!("{} is not saved. Used {base}.", recipe.config.site_name());
            }
            (saved.map_or_else(|| recipe.config.site_name(), name), secret)
        }
    };
    if to_stdout {
        return print(&format!("{}\n", *secret));
    }
    clipboard::copy(&secret)
        .map_err(|e| if e.contains("no clipboard") { "There is no clipboard here. Use --print.".into() } else { e })?;
    eprintln!("Copied the password for {name}. It clears in {} seconds.", passcloud_app::CLEAR_SECONDS);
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
            let made = item.recipe().map_or("kept".into(), SiteRecipe::summary);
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
