use std::io::{self, IsTerminal, Write};

use passcloud_core::{MasterKey, derive_master_key, fingerprint};
use zeroize::Zeroizing;

use crate::Outcome;

/// Gets the master password and turns it into the key. Asks at the terminal even when output is piped.
///
/// `new` asks twice, because a typo in a new vault's master password would only show up later.
pub fn key(from_stdin: bool, new: bool) -> Outcome<MasterKey> {
    let typed = if from_stdin {
        let mut line = Zeroizing::new(String::new());
        io::stdin().read_line(&mut line)?;
        Zeroizing::new(line.strip_suffix('\n').map_or(&**line, |l| l.strip_suffix('\r').unwrap_or(l)).to_owned())
    } else {
        let first = hidden("Master password: ")?;
        if new && *hidden("New vault. Type it again: ")? != *first {
            return Err("Those two don't match. Nothing was saved.".into());
        }
        first
    };
    let key = derive_master_key(&typed).ok_or("Type your master password.")?;
    if !from_stdin {
        eprintln!("◆ {}", fingerprint(&key));
    }
    Ok(key)
}

fn hidden(prompt: &str) -> Outcome<Zeroizing<String>> {
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(|e| format!("Could not ask for the master password: {e}. In a script, use --master-stdin.").into())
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
