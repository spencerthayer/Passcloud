//! Secret references, `passcloud://record/field`: filling them into a template file, and handing them to a
//! program in its environment.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{self, Read},
    path::Path,
    process::{Command, ExitStatus},
};

use passcloud_core::{Action, FieldDef, FieldValue, Item, Session, VaultStore, write_private};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    Outcome,
    actions::{deliver, spend, used},
    args::Deliver,
    commands::print,
    master::confirm,
    records::{self, plain, resolve, stored},
};

pub const SCHEME: &str = "passcloud://";

fn decode(text: &str) -> Outcome<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let digit = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16));
        let (Some(high), Some(low)) = (digit(rest.next()), digit(rest.next())) else {
            return Err(format!("`%` in {text} is not followed by two hex digits.").into());
        };
        bytes.push((high * 16 + low) as u8);
    }
    String::from_utf8(bytes).map_err(|_| format!("{text} is not text.").into())
}

/// The record, field and part that `record/field` names. A record with `/` in its title is written with `%2F`.
pub fn reference<'a>(session: &'a Session, path: &str) -> Outcome<(&'a Item, FieldDef, Option<String>)> {
    let (record, wanted) =
        path.rsplit_once('/').ok_or_else(|| format!("{SCHEME}{path} names no field. Write {SCHEME}record/field."))?;
    let item = resolve(session, &decode(record)?)?;
    let (def, part) = records::field(session, item, &decode(wanted)?)?;
    Ok((item, def, part))
}

/// What a reader of references needs: the open vault, to read and to move counters on.
struct Vault<'a> {
    dir: &'a VaultStore,
    folder: &'a Path,
    session: &'a mut Session,
}

impl Vault<'_> {
    /// The value `record/field` names.
    fn value(&mut self, path: &str) -> Outcome<Zeroizing<String>> {
        let (item, def, part) = reference(self.session, path)?;
        let item = item.clone();
        let taken = records::read(self.session, &item, &def, part.as_deref())?;
        used(self.folder, self.session, &item, Some(&def.id), Action::Inject);
        spend(self.dir, self.session, taken.used)?;
        Ok(taken.text)
    }

    /// Replaces every reference. A bare one ends at a space or punctuation; `{{ … }}` may hold spaces.
    fn fill(&mut self, template: &str) -> Outcome<(Zeroizing<String>, usize)> {
        let mut out = Zeroizing::new(String::with_capacity(template.len()));
        let mut rest = template;
        let mut count = 0;
        while let Some(at) = rest.find(SCHEME) {
            let before = &rest[..at];
            let after = &rest[at + SCHEME.len()..];
            let braced = before.trim_end_matches([' ', '\t']).strip_suffix("{{");
            let closing = braced.and_then(|_| after.split_once("}}")).filter(|(path, _)| !path.contains('\n'));
            let (keep, path, tail) = match (braced, closing) {
                (Some(keep), Some((path, tail))) => (keep, path.trim_end(), tail),
                _ => {
                    let end = after
                        .find(|c: char| c.is_whitespace() || "\"'`<>(){}[]|;,&$\\".contains(c))
                        .unwrap_or(after.len());
                    let path = after[..end].trim_end_matches(['.', ':']);
                    (before, path, &after[path.len()..])
                }
            };
            out.push_str(keep);
            let value = self.value(path)?;
            out.push_str(&value);
            count += 1;
            rest = tail;
        }
        out.push_str(rest);
        Ok((out, count))
    }
}

/// A template file and where its filled text goes.
pub struct Template<'a> {
    pub file: &'a Path,
    pub output: Option<&'a Path>,
    pub print: bool,
    /// Don't ask before replacing the output file.
    pub yes: bool,
    /// Standard input holds the master password, so nothing can be asked.
    pub stdin: bool,
}

pub fn inject(dir: &VaultStore, folder: &Path, session: &mut Session, template: Template) -> Outcome {
    let Template { file: template, output, print: to_stdout, yes, stdin } = template;
    let text = if template == Path::new("-") {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        text
    } else {
        fs::read_to_string(template).map_err(|e| format!("Could not read {}: {e}", template.display()))?
    };
    if let Some(output) = output
        && output.exists()
    {
        confirm(&format!("Replace {}?", output.display()), yes, stdin)?;
    }
    let (filled, count) = Vault { dir, folder, session }.fill(&text)?;
    if count == 0 {
        return Err(format!("There is no {SCHEME} reference in the template.").into());
    }
    match output {
        Some(output) => {
            write_private(output, filled.as_bytes())?;
            eprintln!("Wrote {} with {count} secrets in plain text. Delete it when done.", output.display());
            Ok(())
        }
        // The template ends as it likes; printing adds nothing to it.
        None if to_stdout => print(&filled),
        None => deliver(&filled, &Deliver { print: false, copy: false }, "the filled template"),
    }
}

/// `Stripe API key` is `STRIPE_API_KEY`.
fn variable_name(title: &str) -> String {
    let name: String =
        title.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) { format!("_{name}") } else { name }
}

impl Vault<'_> {
    /// The variables a record holds: its variable sets and pairs, and the secrets it refers to, each named
    /// after the record referred to.
    fn variables(&mut self, record: &str, env: &mut BTreeMap<String, Zeroizing<String>>) -> Outcome {
        let item = resolve(self.session, record)?.clone();
        let mut found = 0;
        let mut others: Vec<Item> = Vec::new();
        for def in self.session.defs(&item) {
            match def.kind.as_str() {
                "environment-variable-set" | "key-value-pairs" => {
                    let Some(Value::Object(set)) = stored(&item, &def.id) else { continue };
                    for (name, value) in set {
                        let value = match value.as_str().and_then(|v| v.strip_prefix(SCHEME)) {
                            Some(path) => self.value(path)?,
                            None => Zeroizing::new(plain(value)),
                        };
                        env.insert(name.clone(), value);
                        found += 1;
                    }
                }
                "environment-variable" => {
                    let Some(value) = stored(&item, &def.id) else { continue };
                    if let (Some(name), Some(value)) = (value["name"].as_str(), value.get("value")) {
                        env.insert(name.to_owned(), Zeroizing::new(plain(value)));
                        found += 1;
                    }
                }
                "record-reference" if def.id == "secrets" => {
                    if let Some(FieldValue::Reference { to }) = item.value(&def.id) {
                        others.extend(to.iter().filter_map(|link| self.session.get(&link.item)).cloned());
                    }
                }
                _ => {}
            }
        }
        for other in others {
            let def = self
                .session
                .defs(&other)
                .into_iter()
                .find(|def| records::concealed(def) && def.copyable() && other.value(&def.id).is_some())
                .ok_or_else(|| format!("{} holds no secret.", other.title))?;
            let taken = records::read(self.session, &other, &def, None)?;
            used(self.folder, self.session, &other, Some(&def.id), Action::Inject);
            spend(self.dir, self.session, taken.used)?;
            env.insert(variable_name(&other.title), taken.text);
            found += 1;
        }
        if found == 0 {
            return Err(format!("{} has no variables.", item.title).into());
        }
        used(self.folder, self.session, &item, None, Action::Inject);
        Ok(())
    }
}

/// Exits as the program did.
pub fn pass_on(status: ExitStatus) -> Outcome {
    if status.success() {
        return Ok(());
    }
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status).map(|signal| 128 + signal);
    #[cfg(not(unix))]
    let signal = None;
    std::process::exit(status.code().or(signal).unwrap_or(1))
}

pub fn run(
    dir: &VaultStore,
    folder: &Path,
    mut session: Session,
    profiles: &[String],
    variables: &[String],
    command: &[OsString],
) -> Outcome {
    if profiles.is_empty() && variables.is_empty() {
        return Err("Say what to pass on: --profile RECORD or --env NAME=passcloud://record/field.".into());
    }
    let mut env = BTreeMap::new();
    let mut vault = Vault { dir, folder, session: &mut session };
    for record in profiles {
        vault.variables(record, &mut env)?;
    }
    for variable in variables {
        let (name, path) = variable
            .split_once('=')
            .and_then(|(name, reference)| Some((name, reference.strip_prefix(SCHEME)?)))
            .ok_or_else(|| format!("Write --env NAME={SCHEME}record/field."))?;
        env.insert(name.to_owned(), vault.value(path)?);
    }
    if let Some(name) = env.iter().find_map(|(name, value)| {
        (name.is_empty() || name.contains(['=', '\0']) || value.contains('\0')).then_some(name)
    }) {
        return Err(format!("The variable {name:?} can't be set.").into());
    }
    // Locked before the program starts.
    drop(session);
    let (program, arguments) = command.split_first().ok_or("Name a program after `--`.")?;
    let status = Command::new(program)
        .args(arguments)
        .envs(env.iter().map(|(name, value)| (name, value.as_str())))
        .status()
        .map_err(|e| format!("Could not run {}: {e}", program.to_string_lossy()))?;
    drop(env);
    pass_on(status)
}
