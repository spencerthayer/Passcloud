//! A record's action sequence: the steps that enter it somewhere, as data. There are three kinds of step and no
//! way to add another, so a record or an import can never run a command or reach the network.

use passcloud_app::{name, now_ms};
use passcloud_core::{FieldDef, FieldValue, Item, Session, VaultStore};
use serde::{Deserialize, Serialize};

use crate::{
    Outcome,
    commands::print,
    records::{self, resolve, stored},
};

/// The custom field a sequence is kept in, so that it is encrypted and synced with its record.
const FIELD: &str = "action-sequence";
const MAX_STEPS: usize = 64;
const MAX_DELAY_MS: u64 = 10_000;

/// Written as `[{"type": "username"}, {"key": "tab"}, {"delay": 500}]`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    /// Type the value of a field of the same record.
    Type(String),
    Key(Key),
    /// Wait, in milliseconds.
    Delay(u64),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Key {
    Tab,
    Enter,
    Space,
}

impl Step {
    fn parse(text: &str) -> Outcome<Self> {
        let wrong = || format!("{text:?} is not a step. Write type:FIELD, key:tab, key:enter, key:space or delay:MS.");
        let (kind, rest) = text.split_once(':').ok_or_else(wrong)?;
        Ok(match (kind, rest) {
            ("type", field) if !field.is_empty() => Self::Type(field.to_owned()),
            ("key", "tab") => Self::Key(Key::Tab),
            ("key", "enter") => Self::Key(Key::Enter),
            ("key", "space") => Self::Key(Key::Space),
            ("delay", ms) => Self::Delay(ms.parse().map_err(|_| wrong())?),
            _ => return Err(wrong().into()),
        })
    }

    fn written(&self) -> String {
        match self {
            Self::Type(field) => format!("type:{field}"),
            Self::Key(Key::Tab) => "key:tab".into(),
            Self::Key(Key::Enter) => "key:enter".into(),
            Self::Key(Key::Space) => "key:space".into(),
            Self::Delay(ms) => format!("delay:{ms}"),
        }
    }
}

/// Whether every step can be carried out on this record. A field named by its label is renamed to its ID.
fn check(session: &Session, item: &Item, steps: &mut [Step]) -> Outcome {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(format!("A sequence has 1 to {MAX_STEPS} steps.").into());
    }
    for step in steps {
        match step {
            Step::Type(wanted) => {
                let (def, part) = records::field(session, item, wanted)?;
                if part.is_some() || !def.copyable() || def.id == FIELD {
                    return Err(format!("{wanted} can't be typed.").into());
                }
                *wanted = def.id;
            }
            Step::Delay(ms) if *ms == 0 || *ms > MAX_DELAY_MS => {
                return Err(format!("A delay is 1 to {MAX_DELAY_MS} milliseconds.").into());
            }
            Step::Delay(_) | Step::Key(_) => {}
        }
    }
    Ok(())
}

/// The checked sequence of a record.
fn read(session: &Session, item: &Item) -> Outcome<Vec<Step>> {
    let value = stored(item, FIELD).ok_or_else(|| format!("{} has no action sequence.", item.title))?;
    let mut steps = Vec::<Step>::deserialize(value)
        .map_err(|_| format!("The action sequence of {} has a step that is not type, key or delay.", item.title))?;
    check(session, item, &mut steps)?;
    Ok(steps)
}

pub fn show(session: &Session, record: &str, as_json: bool) -> Outcome {
    let steps = read(session, resolve(session, record)?)?;
    if as_json {
        return print(&format!("{}\n", serde_json::to_string(&steps)?));
    }
    print(&steps.iter().map(|step| step.written() + "\n").collect::<String>())
}

pub fn set(dir: &VaultStore, session: &mut Session, record: &str, steps: &[String]) -> Outcome {
    let mut item = resolve(session, record)?.clone();
    let mut steps = steps.iter().map(|step| Step::parse(step)).collect::<Outcome<Vec<_>>>()?;
    check(session, &item, &mut steps)?;
    if !item.custom.iter().any(|def| def.id == FIELD) {
        item.custom.push(FieldDef::new(FIELD, "Action sequence", "json"));
    }
    item.set_value(FIELD, Some(FieldValue::stored(serde_json::to_value(&steps)?)));
    let saved = name(&item);
    dir.save(session, item, now_ms())?;
    eprintln!("Saved the sequence of {saved}.");
    Ok(())
}

pub fn remove(dir: &VaultStore, session: &mut Session, record: &str) -> Outcome {
    let mut item = resolve(session, record)?.clone();
    if item.value(FIELD).is_none() {
        return Err(format!("{} has no action sequence.", item.title).into());
    }
    item.set_value(FIELD, None);
    item.custom.retain(|def| def.id != FIELD);
    let saved = name(&item);
    dir.save(session, item, now_ms())?;
    eprintln!("Removed the sequence of {saved}.");
    Ok(())
}
