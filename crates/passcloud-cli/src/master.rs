use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::Path,
};

use passcloud_core::{Keys, ProfileFile, RecoverySecret, SecurityMode, write_private};
use zeroize::Zeroizing;

use crate::Outcome;

/// Where the secrets come from.
pub struct Secrets<'a> {
    /// Master password, then recovery secret, one line each.
    pub stdin: bool,
    pub recovery_file: Option<&'a Path>,
}

pub struct Typed {
    pub master: Zeroizing<String>,
    pub recovery: Option<RecoverySecret>,
}

impl Typed {
    /// Runs Argon2id, and at the terminal shows the fingerprint.
    pub fn keys(&self, secrets: &Secrets, setup: &ProfileFile) -> Outcome<Keys> {
        let keys = Keys::derive(&self.master, self.recovery.as_ref(), setup)?;
        if !secrets.stdin {
            eprintln!("◆ {}", keys.fingerprint());
        }
        Ok(keys)
    }
}

impl Secrets<'_> {
    /// Asks at the terminal even when output is piped.
    ///
    /// `twice` is for a password that nothing can check: a typo would only show up later. A new one has to
    /// be at least `shortest` characters.
    pub fn master(&self, twice: bool, shortest: usize) -> Outcome<Zeroizing<String>> {
        let first = if self.stdin { line()? } else { hidden("Master password: ")? };
        if first.chars().count() < shortest {
            return Err(format!("Use at least {shortest} characters. Five or more random words is best.").into());
        }
        if !self.stdin && twice && *hidden("Type it again: ")? != *first {
            return Err("Those two don't match. Nothing was saved.".into());
        }
        Ok(first)
    }

    /// The existing recovery secret of a vault, if its mode has one.
    pub fn recovery(&self, mode: SecurityMode) -> Outcome<Option<RecoverySecret>> {
        if mode == SecurityMode::Standard {
            return match self.recovery_file {
                Some(_) => Err("This vault has no recovery secret.".into()),
                None => Ok(None),
            };
        }
        let text = match self.recovery_file {
            Some(path) => {
                Zeroizing::new(fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?)
            }
            None if self.stdin => {
                let text = line()?;
                if text.trim().is_empty() {
                    return Err("This vault also needs its recovery secret. Add --recovery-secret-file, or send it \
                                on the second line."
                        .into());
                }
                text
            }
            None => hidden("Recovery secret: ")?,
        };
        Ok(Some(RecoverySecret::parse(&text)?))
    }

    /// A secret value of a record: the next line of standard input, or typed unseen.
    pub fn value(&self, label: &str) -> Outcome<Zeroizing<String>> {
        let value = if self.stdin { line()? } else { hidden(&format!("{label}: "))? };
        if value.is_empty() {
            return Err(format!("No value was given for {label}.").into());
        }
        Ok(value)
    }

    /// Typed unseen; nothing typed means leave it as it is.
    pub fn value_or_keep(&self, label: &str) -> Outcome<Zeroizing<String>> {
        hidden(&format!("{label}: "))
    }

    /// A new recovery secret, saved by the user before anything depends on it: written to the given file,
    /// or shown and typed back.
    pub fn new_recovery(&self) -> Outcome<RecoverySecret> {
        let secret = RecoverySecret::generate();
        let text = secret.reveal();
        if let Some(path) = self.recovery_file {
            if path.exists() {
                return Err(format!("{} exists. Name a new file for the recovery secret.", path.display()).into());
            }
            write_private(path, format!("{}\n", *text).as_bytes())?;
            eprintln!("Wrote the recovery secret to {}. Move it somewhere safe.", path.display());
            return Ok(secret);
        }
        if self.stdin || !io::stdin().is_terminal() {
            return Err("Add --recovery-secret-file to say where the new recovery secret goes.".into());
        }
        eprintln!(
            "Your recovery secret:\n\n    {}\n\nWrite it down and keep it apart from your backups. Without it, \
             or your master password, every password is lost.",
            *text
        );
        if RecoverySecret::parse(&hidden("Type or paste it back: ")?)?.reveal() != text {
            return Err("That is not the secret above. Nothing was saved.".into());
        }
        Ok(secret)
    }
}

fn line() -> Outcome<Zeroizing<String>> {
    let mut line = Zeroizing::new(String::new());
    io::stdin().read_line(&mut line)?;
    let length = line.trim_end_matches(['\r', '\n']).len();
    line.truncate(length);
    Ok(line)
}

fn hidden(prompt: &str) -> Outcome<Zeroizing<String>> {
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(|e| format!("Could not ask for it: {e}. In a script, use --master-stdin.").into())
}

/// Asks before something that is hard to take back.
pub fn confirm(question: &str, yes: bool, stdin_used: bool) -> Outcome {
    if yes {
        return Ok(());
    }
    if stdin_used || !io::stdin().is_terminal() {
        return Err(format!("{question} Add --yes to go ahead.").into());
    }
    eprint!("{question} [y/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err("Nothing was changed.".into())
    }
}
