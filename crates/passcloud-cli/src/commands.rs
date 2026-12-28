use std::io::{self, Write};

use clap::ValueEnum;
use passcloud_app::{MIN_MASTER, clipboard, default_vault, name, now_ms, system_keeper, this_year, vault_at};
use passcloud_core::{
    Action, Error, Header, Item, Memory, ProfileFile, RecoverySecret, SecurityMode, Session, SiteConfig, Source,
    VaultStore, read_backup,
};

use crate::{
    Outcome, actions,
    args::{
        Args, Command, Deliver, FolderAction, McpAction, PassAction, RecipeArgs, SequenceAction, SettingName, Switch,
        SyncAction, TagAction, TemplateAction,
    },
    attach, grants,
    master::{Secrets, Typed, confirm},
    mcp, organize, pass, records, refs, sequence, sync, transfer, tui,
};

pub fn run(args: Args) -> Outcome {
    let folder = match args.vault_dir {
        Some(path) => path,
        None => default_vault().ok_or("No home folder found. Use --vault-dir.")?,
    };
    let dir = vault_at(&folder);
    let stdin = args.master_stdin;
    // An agent's host starts the MCP server without a terminal, so it asks as ssh does.
    let askpass = match &args.command {
        Some(Command::Mcp { action: None, .. }) => std::env::var_os("SSH_ASKPASS").filter(|p| !p.is_empty()),
        _ => None,
    };
    let secrets = Secrets { stdin, recovery_file: args.recovery_secret_file.as_deref(), askpass };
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
        Command::Attach { action } => {
            let mut session = unlock(&dir, &secrets)?.0;
            attach::run(&dir, &mut session, action, stdin)
        }
        Command::Sync { action: Some(SyncAction::Status) } => sync::status(&folder),
        Command::Sync { action: Some(SyncAction::Clone { url }) } => sync::clone(&folder, &url, &secrets),
        Command::Sync { action } => sync::run(&dir, &folder, unlock(&dir, &secrets)?, &secrets, action),
        Command::Mcp { action, idle } => {
            let session = unlock(&dir, &secrets)?.0;
            match action {
                None => mcp::serve(&dir, &folder, session, idle.0),
                Some(McpAction::Grant { what }) => grants::grant(&session, what),
                Some(McpAction::Revoke { what }) => grants::revoke(&session, what),
                Some(McpAction::Grants { json }) => grants::list(&session, json),
            }
        }
        Command::Sequence { action } => {
            let mut session = unlock(&dir, &secrets)?.0;
            match action {
                SequenceAction::Show { record, json } => sequence::show(&session, &record, json),
                SequenceAction::Set { record, steps } => sequence::set(&dir, &mut session, &record, &steps),
                SequenceAction::Remove { record } => sequence::remove(&dir, &mut session, &record),
            }
        }
        Command::Pass { action } => match action {
            PassAction::List { store, json } => pass::list(&store, json),
            PassAction::Get { name, field, to, store } => pass::get(&store, &name, field.as_deref(), &to),
            PassAction::Import { names, store } => {
                // A store that is not there is told before asking for the password.
                let mut session = unlock(&dir, &secrets)?.0;
                pass::import(&dir, &mut session, &store, &names)
            }
        },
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
        Command::Get { site, login, to, field, recipe } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let Some(field) = field else {
                return get(&folder, &session, &site, login.as_deref(), &to, &recipe);
            };
            if recipe.any() {
                return Err("A recipe changes the password only. Leave out --field.".into());
            }
            let item = match pick(&session, &site, login.as_deref())? {
                Some(item) => item,
                None if login.is_none() => records::resolve(&session, &site)?,
                None => return Err(format!("{site} is not saved.").into()),
            }
            .clone();
            actions::get_field(&dir, &folder, &mut session, item, &field, &to)
        }
        Command::List { json, template, folder, tag, trashed } => records::list(
            &unlock(&dir, &secrets)?.0,
            json,
            template.as_deref(),
            folder.as_deref(),
            tag.as_deref(),
            trashed,
        ),
        Command::Show { record, json } => records::show(&unlock(&dir, &secrets)?.0, &record, json),
        Command::Add { template, title, values, folder, tags } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let new = records::New { template: &template, title, values: &values, folder: folder.as_deref(), tags };
            records::add(&dir, &mut session, new, &secrets)
        }
        Command::Edit { record, title, values, unset, folder, no_folder, tags, favorite, archived, yes } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let change = records::Change {
                record: &record,
                title,
                values: &values,
                unset,
                folder: folder.as_deref(),
                no_folder,
                tags,
                favorite,
                archived,
                yes,
            };
            records::edit(&dir, &mut session, change, &secrets)
        }
        Command::Trash { record } => records::trash(&dir, &mut unlock(&dir, &secrets)?.0, &record),
        Command::Restore { record } => records::restore(&dir, &mut unlock(&dir, &secrets)?.0, &record),
        Command::Templates { action } => {
            let mut session = unlock(&dir, &secrets)?.0;
            match action.unwrap_or(TemplateAction::List) {
                TemplateAction::List => organize::template_list(&session),
                TemplateAction::Show { template } => organize::template_show(&session, &template),
                TemplateAction::Export { template } => organize::template_export(&session, &template),
                TemplateAction::Add { file } => organize::template_add(&dir, &mut session, &file),
                TemplateAction::Remove { template } => organize::template_remove(&dir, &mut session, &template),
            }
        }
        Command::Search { query, json } => actions::search(&folder, &unlock(&dir, &secrets)?.0, &query.join(" "), json),
        Command::Otp { record, field, to } => {
            let mut session = unlock(&dir, &secrets)?.0;
            actions::otp(&dir, &folder, &mut session, &record, field.as_deref(), &to)
        }
        Command::Generate(options) => actions::generate(&options),
        Command::Folder { action } => {
            let mut session = unlock(&dir, &secrets)?.0;
            match action.unwrap_or(FolderAction::List) {
                FolderAction::List => organize::folder_list(&session),
                FolderAction::New { name, parent } => {
                    organize::folder_new(&dir, &mut session, &name, parent.as_deref())
                }
                FolderAction::Rename { folder, name } => organize::folder_rename(&dir, &mut session, &folder, &name),
                FolderAction::Remove { folder, yes } => {
                    organize::folder_remove(&dir, &mut session, &folder, yes, stdin)
                }
            }
        }
        Command::Tag { action } => {
            let mut session = unlock(&dir, &secrets)?.0;
            match action.unwrap_or(TagAction::List) {
                TagAction::List => organize::tag_list(&session),
                TagAction::Add { record, tags } => organize::tag_change(&dir, &mut session, &record, &tags, true),
                TagAction::Remove { record, tags } => organize::tag_change(&dir, &mut session, &record, &tags, false),
            }
        }
        Command::Health { json } => actions::health(&folder, &unlock(&dir, &secrets)?.0, json),
        Command::Open { record } => actions::open(&folder, &unlock(&dir, &secrets)?.0, &record),
        Command::Related { record } => actions::related(&unlock(&dir, &secrets)?.0, &record),
        Command::Connect { record } => actions::connect(&folder, unlock(&dir, &secrets)?.0, &record),
        Command::Run { profiles, env, command } => {
            refs::run(&dir, &folder, unlock(&dir, &secrets)?.0, &profiles, &env, &command)
        }
        Command::Inject { template, output, print, yes } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let template = refs::Template { file: &template, output: output.as_deref(), print, yes, stdin };
            refs::inject(&dir, &folder, &mut session, template)
        }
        #[cfg(unix)]
        Command::SshAgent { socket, confirm, idle } => {
            crate::agent::run(unlock(&dir, &secrets)?.0, socket.as_deref(), confirm, idle.0)
        }
        #[cfg(not(unix))]
        Command::SshAgent { .. } => Err("The SSH agent needs a Unix socket, which this system lacks.".into()),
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
            let item = match pick(&session, &site, login.as_deref())? {
                Some(item) => item,
                None if login.is_none() => {
                    let all = session.items().into_iter().chain(session.trashed()).collect();
                    records::lookup(&session, &site, all)?.ok_or_else(|| format!("{site} is not saved."))?
                }
                None => return Err(format!("{site} is not saved.").into()),
            };
            let warning = if item.is_kept() { " Its password cannot be made again." } else { "" };
            let (id, name) = (item.id.clone(), name(item));
            confirm(&format!("Delete {name}?{warning}"), yes, stdin)?;
            dir.remove(&mut session, &id, now_ms())?;
            eprintln!("Deleted {name}.");
            Ok(())
        }
        Command::Import { file, format, template, map, keyfile, name } => {
            // A backup that is not there is told before asking for the password.
            if file.as_os_str() != "-" {
                std::fs::metadata(&file).map_err(|e| format!("Could not read {}: {e}", file.display()))?;
            }
            let (mut session, typed) = unlock(&dir, &secrets)?;
            let incoming = transfer::Incoming { file, format, template, map, keyfile, name };
            transfer::import(&dir, &mut session, &typed, &secrets, incoming)
        }
        Command::Export { file, format, record, yes_plaintext, yes } => {
            let mut session = unlock(&dir, &secrets)?.0;
            let out = transfer::Outgoing { file: &file, format, record: record.as_deref(), yes_plaintext, yes };
            if transfer::export(&session, &secrets, out)? {
                saved_elsewhere(&dir, &mut session)?;
            }
            Ok(())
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
    let location = dir.location();
    let folder = std::path::Path::new(&location);
    // A sync service can rename vault.json, or leave it cut short, and keep a good copy beside it.
    let (setup, broken) = match header(dir) {
        Ok(header) => (header.setup(), false),
        Err(e) => (passcloud_app::sync::missing_header(folder).ok_or(e)?.setup(), true),
    };
    let mode = setup.profile.security_mode;
    let master = secrets.master(false, 0)?;
    let kept = kept(secrets, &setup);
    let mut used_kept = kept.is_some();
    let recovery = match kept {
        Some(secret) => Some(secret),
        None => secrets.recovery(mode)?,
    };
    let mut typed = Typed { master, recovery };
    if broken && passcloud_app::sync::repair_header(folder, &typed.master, typed.recovery.as_ref())? {
        eprintln!("Put vault.json back from a copy a sync service made.");
    }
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

fn get(
    folder: &std::path::Path,
    session: &Session,
    site: &str,
    login: Option<&str>,
    to: &Deliver,
    options: &RecipeArgs,
) -> Outcome {
    let mut saved = pick(session, site, login)?;
    // A record named by its title or ID rather than a site.
    if saved.is_none() && login.is_none() && !options.any() {
        saved = records::lookup(session, site, session.items())?;
    }
    let (name, secret) = match saved {
        Some(item) if !options.any() => {
            let value = item.password().ok_or_else(|| {
                let fields: Vec<String> = item.fields.iter().map(|f| f.id.clone()).collect();
                format!("{} has no password. Name a field with --field: {}.", item.title, fields.join(", "))
            })?;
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
    if let Some(item) = saved {
        actions::used(folder, session, item, Some("password"), Action::Copy);
    }
    actions::deliver(&secret, to, &format!("the password for {name}"))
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

/// Writes to standard output. A reader that stops early, like `head`, is not a problem.
pub fn print(text: &str) -> Outcome {
    match io::stdout().write_all(text.as_bytes()).and_then(|()| io::stdout().flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}
