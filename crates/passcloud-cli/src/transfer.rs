//! Bringing records in from other programs, and writing them out.

use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use passcloud_app::{describe, now_ms, this_year};
use passcloud_core::{
    Credentials, Error, Session, Source, VaultStore,
    export::Export,
    import::{self, Format, ImportError, Imported, Mapping},
    write_private,
};
use zeroize::Zeroizing;

use crate::{
    Outcome,
    args::ExportFormat,
    master::{Secrets, Typed, confirm},
    records::{resolve, today},
};

/// As much as the importers take.
const MAX_INPUT: u64 = 64 * 1024 * 1024;

fn read(file: &Path) -> Outcome<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    let problem = |e| format!("Could not read {}: {e}", file.display());
    if file == Path::new("-") {
        io::stdin().take(MAX_INPUT + 1).read_to_end(&mut bytes).map_err(problem)?;
    } else {
        fs::File::open(file).map_err(problem)?.take(MAX_INPUT + 1).read_to_end(&mut bytes).map_err(problem)?;
    }
    if bytes.len() as u64 > MAX_INPUT {
        return Err(format!("{} is larger than 64 MiB.", file.display()).into());
    }
    Ok(bytes)
}

fn format_name(format: Format) -> String {
    format!("{format:?}").to_lowercase()
}

pub struct Incoming {
    pub file: PathBuf,
    pub format: Option<String>,
    pub template: Option<String>,
    pub map: Vec<String>,
    pub keyfile: Option<PathBuf>,
    pub name: Option<String>,
}

pub fn import(
    dir: &VaultStore,
    session: &mut Session,
    typed: &Typed,
    secrets: &Secrets,
    incoming: Incoming,
) -> Outcome {
    let bytes = read(&incoming.file)?;
    let chosen = incoming.format.as_deref().map(str::to_lowercase);
    let backup = match chosen.as_deref() {
        Some("passcloud" | "backup") => true,
        Some(_) => false,
        None => std::str::from_utf8(&bytes).is_ok_and(|text| match Source::parse(text) {
            Ok(_) => true,
            // Ours, though not one this version reads: let it say why.
            Err(e) => matches!(e, Error::V3Backup | Error::Prerelease | Error::UnsupportedVersion),
        }),
    };
    if backup {
        let text = std::str::from_utf8(&bytes).map_err(|_| Error::NotABackup)?;
        let credentials = Some(Credentials { master: &typed.master, secret: typed.recovery.as_ref() });
        eprintln!("{}", describe(&dir.import(session, text, now_ms(), credentials)?));
        return Ok(());
    }
    let filename = incoming
        .name
        .clone()
        .unwrap_or_else(|| incoming.file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
    let format = match &chosen {
        Some(chosen) => {
            let chosen: String = chosen.chars().filter(char::is_ascii_alphanumeric).collect();
            Format::ALL.iter().copied().find(|f| format_name(*f) == chosen).ok_or_else(|| {
                let all: Vec<String> = Format::ALL.iter().map(|f| format_name(*f)).collect();
                format!("The formats are passcloud, {}.", all.join(", "))
            })?
        }
        None => import::detect(&bytes, &filename).ok_or(ImportError::UnknownFormat)?,
    };
    let fields = incoming
        .map
        .iter()
        .map(|entry| {
            let (column, field) = entry.split_once('=').ok_or("Write --map COLUMN=FIELD.")?;
            Ok((column.to_owned(), field.to_owned()))
        })
        .collect::<Outcome<Vec<_>>>()?;
    let mapping = (incoming.template.is_some() || !fields.is_empty()).then(|| Mapping {
        schema: incoming.template.clone().unwrap_or_default(),
        fields,
        ..Mapping::default()
    });
    let keyfile = incoming.keyfile.as_deref().map(read).transpose()?;
    let mut options = import::Options {
        filename: &filename,
        password: None,
        keyfile: keyfile.as_ref().map(|k| k.as_slice()),
        mapping: mapping.as_ref(),
    };
    let password;
    let imported = match import::import(format, &bytes, &options) {
        // A KeePass file may open with its key file alone, so ask only once it did not.
        Err(ImportError::NeedsPassword) => {
            password = secrets.value("File password")?;
            options.password = Some(&password);
            import::import(format, &bytes, &options)?
        }
        result => result?,
    };
    save(dir, session, imported)
}

pub fn save(dir: &VaultStore, session: &mut Session, imported: Imported) -> Outcome {
    let Imported { items, folders, warnings } = imported;
    let count = items.len();
    for item in folders.into_iter().chain(items) {
        dir.save(session, item, now_ms())?;
    }
    for warning in warnings {
        eprintln!("{warning}");
    }
    eprintln!("Imported {count} records.");
    Ok(())
}

pub struct Outgoing<'a> {
    pub file: &'a Path,
    pub format: ExportFormat,
    pub record: Option<&'a str>,
    pub yes_plaintext: bool,
    pub yes: bool,
}

/// Writes the vault out. Returns whether what was written restores the vault.
pub fn export(session: &Session, secrets: &Secrets, out: Outgoing) -> Outcome<bool> {
    let plaintext = !matches!(out.format, ExportFormat::Backup | ExportFormat::Kdbx);
    if plaintext && !out.yes_plaintext {
        return Err("This writes your secrets in plain text, where anyone who reads the file has them. Add \
                    --yes-plaintext to go ahead."
            .into());
    }
    if out.record.is_some() != (out.format == ExportFormat::Env) {
        return Err("Use --record with --format env, and only with it.".into());
    }
    if out.file.exists() {
        confirm(&format!("Replace {}?", out.file.display()), out.yes, secrets.stdin)?;
    }
    if out.format == ExportFormat::Backup {
        write_private(out.file, session.export().as_bytes())?;
        eprintln!("Wrote {} accounts to {}.", session.items().len(), out.file.display());
        return Ok(true);
    }
    let export = Export::of(session, this_year(), today());
    let exported = match out.format {
        ExportFormat::Json => export.json(),
        ExportFormat::Csv => export.csv(),
        ExportFormat::Kdbx => {
            let password = secrets.value("Password for the new database")?;
            if !secrets.stdin && *secrets.value("Type it again")? != *password {
                return Err("Those two don't match. Nothing was written.".into());
            }
            export.kdbx(&password)?
        }
        ExportFormat::Env => export.env(resolve(session, out.record.unwrap_or_default())?),
        ExportFormat::SshConfig => export.ssh_config(),
        ExportFormat::OtpUris => export.otp_uris(),
        ExportFormat::Backup => unreachable!("written above"),
    };
    write_private(out.file, &exported.bytes)?;
    for warning in &exported.warnings {
        eprintln!("{warning}");
    }
    eprintln!("Wrote {}.", out.file.display());
    if plaintext {
        eprintln!("Warning: that file holds your secrets in plain text. Delete it as soon as you have used it.");
    }
    Ok(false)
}
