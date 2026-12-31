//! The data model through the app, by keys and clicks alone.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use passcloud_core::{
    Display, FieldDef, FieldValue, Id, Item, ItemKind, Keys, Memory, ProfileFile, SecurityMode, Session, VaultStore,
};
use serde_json::{Value, json};

use crate::{
    Action, App, Control, Dialog, Did, Flow, Focus, Folders, Key, Kind, Leave, Nowhere, Op, Scope, TextField,
    layout::LAYOUTS, show::Look,
};

const NOW: u64 = 1_800_000_000_000;

struct Ui {
    app: App,
    copied: Arc<Mutex<Vec<String>>>,
    /// The seconds after which each copy is cleared.
    cleared: Arc<Mutex<Vec<u64>>>,
}

fn setup() -> ProfileFile {
    let mut setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    setup.profile.profile_id = "a".repeat(26).parse::<Id>().unwrap();
    setup
}

/// Unlocked, with keys given rather than derived.
fn ui(dir: &Path) -> Ui {
    let mut ui = ui_before_backup(dir);
    ui.app.exported();
    ui.app.dialog = None;
    ui
}

fn ui_before_backup(dir: &Path) -> Ui {
    let setup = setup();
    let keys = || Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
    let dir = VaultStore::folder(dir);
    if !dir.exists() {
        dir.create(&mut Session::create_with(keys(), &setup).unwrap()).unwrap();
    }
    let copied = Arc::new(Mutex::new(Vec::new()));
    let cleared = Arc::new(Mutex::new(Vec::new()));
    let (log, times) = (copied.clone(), cleared.clone());
    let copy = move |text: &str, seconds| {
        log.lock().unwrap().push(text.to_owned());
        times.lock().unwrap().push(seconds);
        Ok(())
    };
    let mut app = App::new(dir, Box::new(copy), Box::new(Nowhere));
    app.tick(NOW, 2027);
    app.unlock(keys());
    Ui { app, copied, cleared }
}

impl Ui {
    fn press(&mut self, keys: &str) -> &mut Self {
        for key in keys.split_whitespace() {
            self.app.key(key.parse().unwrap());
        }
        self
    }

    fn typed(&mut self, text: &str) -> &mut Self {
        text.chars().for_each(|c| self.app.key(Key::Char(c)));
        self
    }

    /// Runs a command by name, from the command list.
    fn command(&mut self, name: &str) -> &mut Self {
        self.press("ctrl+p").typed(name).press("enter")
    }

    /// Picks the first line of the open list that matches.
    fn pick(&mut self, filter: &str) -> &mut Self {
        assert!(matches!(self.app.dialog, Some(Dialog::Pick(_))), "no list is open for {filter}");
        self.typed(filter).press("enter")
    }

    fn controls(&self) -> Vec<Control> {
        match &self.app.dialog {
            Some(Dialog::Sheet(sheet)) => sheet.controls(&self.app),
            _ => panic!("no sheet is open"),
        }
    }

    fn control(&self, key: &str) -> Control {
        let all = self.controls();
        let keys: Vec<&str> = all.iter().map(|c| c.key.as_str()).collect();
        all.iter().find(|c| c.key == key).unwrap_or_else(|| panic!("no {key} in {keys:?}")).clone()
    }

    /// A control of the sheet under the open dialog.
    fn control_under(&self, key: &str) -> Control {
        let Some(Dialog::Sheet(sheet)) = self.app.below.last() else { panic!("no sheet is underneath") };
        sheet.controls(&self.app).into_iter().find(|c| c.key == key).unwrap()
    }

    /// Walks down the sheet to a control.
    fn go(&mut self, key: &str) -> &mut Self {
        for _ in 0..200 {
            if self.control(key).live {
                return self;
            }
            self.press("down");
        }
        panic!("the keys never reach {key}");
    }

    /// Goes to a text control and replaces what is in it.
    fn fill(&mut self, key: &str, text: &str) -> &mut Self {
        self.go(key);
        if let Some(Dialog::Sheet(sheet)) = &mut self.app.dialog {
            sheet.input.key(Key::End);
        }
        self.press("ctrl+u").typed(text)
    }

    fn json(&self) -> Value {
        serde_json::to_value(self.app.screen(|_| "")).unwrap()
    }

    fn shows(&self, text: &str) -> bool {
        self.json().to_string().contains(text)
    }

    fn status(&self) -> &str {
        self.app.status().map_or("", |s| &s.text)
    }

    fn copied(&self) -> String {
        self.copied.lock().unwrap().last().cloned().unwrap_or_default()
    }

    fn find(&self, title: &str) -> Item {
        let session = self.app.session.as_ref().unwrap();
        let all = session.items().into_iter().chain(session.trashed());
        all.into_iter().find(|i| i.title == title).unwrap_or_else(|| panic!("no record {title}")).clone()
    }

    fn titles(&self) -> Vec<String> {
        self.app.rows().into_iter().map(|row| row.title).collect()
    }

    fn value(&self, title: &str, field: &str) -> Value {
        match self.find(title).value(field) {
            Some(passcloud_core::FieldValue::Stored { value }) => value.reveal().clone(),
            Some(passcloud_core::FieldValue::Reference { to }) => to.iter().map(|l| l.item.to_string()).collect(),
            Some(other) => panic!("{field} is {other:?}"),
            None => Value::Null,
        }
    }

    /// A new record of a built-in template, with some text filled in, saved.
    fn make(&mut self, template: &str, fields: &[(&str, &str)]) -> &mut Self {
        self.press("ctrl+n").pick(template);
        for (key, text) in fields {
            self.fill(key, text);
        }
        self.press("ctrl+s");
        assert!(self.app.dialog.is_none(), "not saved: {}", self.json()["vault"]["dialog"]);
        self
    }
}

#[test]
fn a_pasted_onepassword_item_is_concealed_and_only_saved_after_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let item = r#"{
        "templateUuid": "001",
        "overview": {"title": "Imported login", "url": "https://example.test"},
        "details": {"fields": [{"designation": "password", "type": "P", "value": "fake-import-password"}]}
    }"#;
    let paste = |ui: &mut Ui, text: &str| {
        ui.app.apply(Did::Control { key: "json".into(), op: Op::Text(text.into()) });
    };
    ui.command("new folder").fill("name", "Work/Logins").press("ctrl+s");
    let Scope::Folder(folder) = ui.app.scope.clone() else { panic!("expected folder") };
    ui.press("ctrl+n").pick("import 1password");
    ui.app.paste(item);
    assert!(ui.control("json").value.is_empty());
    assert!(!ui.shows("fake-import-password"));
    ui.go("preview-item").press("enter");
    assert!(ui.shows("Imported login"));
    assert!(ui.titles().is_empty());

    paste(&mut ui, r#"{"fake-import-password":"#);
    ui.press("ctrl+s");
    assert!(ui.titles().is_empty());
    assert!(ui.shows("Preview the record first"));
    ui.go("preview-item").press("enter");
    assert!(ui.shows("Not valid JSON"));
    assert!(!ui.shows("fake-import-password"));
    assert!(ui.titles().is_empty());

    paste(&mut ui, item);
    ui.go("preview-item").press("enter").go("save").press("enter");
    assert_eq!(ui.status(), "Imported 1 record.");
    assert_eq!(ui.value("Imported login", "password"), json!("fake-import-password"));
    assert_eq!(ui.find("Imported login").folder, Some(folder));
}

#[test]
fn a_server_record_is_made_read_and_edited_by_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n");
    assert!(ui.shows("Common") && ui.shows("Infrastructure and software development"));
    ui.pick("server");
    assert!(ui.shows("New server"));
    ui.fill("f/hostname", "web-01.example.com");
    // A dropdown steps with the arrows and opens a list with enter.
    ui.go("f/environment").press("enter").pick("prod");
    assert_eq!(ui.control("f/environment").value, "Production");
    ui.go("add/f/ipv4").press("enter").typed("10.0.0.1");
    ui.fill("tags", "work, linux").press("ctrl+s");
    assert_eq!(ui.status(), "Saved web-01.example.com (Production).");
    assert_eq!(ui.value("web-01.example.com (Production)", "ipv4"), json!(["10.0.0.1"]));
    assert_eq!(ui.find("web-01.example.com (Production)").tags, ["work", "linux"]);
    let item = &ui.json()["vault"]["item"];
    assert_eq!(item["about"], "Server · #work · #linux");
    assert_eq!(item["password"], false);
    assert_eq!(item["fields"][0]["lines"], json!(["web-01.example.com"]));
    assert_eq!(ui.json()["vault"]["rows"][0]["side"], "Server");

    // Enter on the list copies the first thing the record holds, and a field copies itself.
    ui.press("esc esc enter");
    assert_eq!(ui.copied(), "web-01.example.com");
    ui.press("tab tab down enter");
    assert_eq!(ui.copied(), "10.0.0.1");
    assert!(ui.status().starts_with("Copied the ipv4 addresses of"), "{}", ui.status());

    ui.press("e");
    ui.fill("f/os", "Debian").press("esc");
    assert!(ui.shows("Discard it?"));
    ui.press("esc");
    assert_eq!(ui.control("f/os").value, "Debian", "kept editing");
    ui.press("esc enter");
    assert!(ui.app.dialog.is_none() && ui.value("web-01.example.com (Production)", "os").is_null());
}

/// Typing a site and pressing Enter copies the same password as a login made through the picker.
#[test]
fn a_login_from_the_picker_keeps_the_fast_path() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.typed("github.com").press("enter");
    let fast = ui.copied();
    ui.press("esc ctrl+n enter");
    ui.go("add/f/websites").press("enter").typed("https://github.com/login").press("ctrl+s");
    assert!(ui.app.dialog.is_none());
    let item = ui.find("github.com");
    assert!(item.recipe().is_some() && item.site.as_deref() == Some("github.com"));
    ui.press("esc").typed("github.com").press("enter");
    assert_eq!(ui.copied(), fast);

    // Its username belongs to the recipe, and its websites are fields like any other.
    ui.press("ctrl+e");
    assert_eq!(ui.control("f/username").kind, Kind::Readonly);
    assert_eq!(ui.control("f/password").value, "made from your master password");
    ui.go("keep/password").press("enter");
    ui.fill("f/password", "hunter2hunter2").press("ctrl+s");
    assert!(ui.find("github.com").recipe().is_none());
    ui.press("esc").typed("github").press("enter");
    assert_eq!(ui.copied(), "hunter2hunter2");
}

#[test]
fn every_template_opens_and_every_control_is_reachable() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    for schema in passcloud_core::builtins() {
        ui.app.new_record(&schema.id);
        let all = ui.controls();
        assert!(all.len() > 4, "{}", schema.id);
        // Fill each list with an entry, so that its controls are made too.
        for add in all.iter().filter(|c| c.key.starts_with("add/")) {
            ui.app.apply(Did::Control { key: add.key.clone(), op: Op::Press });
        }
        let keys: Vec<String> = ui.controls().into_iter().map(|c| c.key).collect();
        let mut seen = keys.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), keys.len(), "{}: two controls share a key in {keys:?}", schema.id);
        ui.json();
        ui.app.dialog = None;
    }
}

#[test]
fn nested_lists_and_choices_save_without_replacing_sibling_values() {
    use passcloud_core::Schema;

    let tmp = tempfile::tempdir().unwrap();
    let mut app = ui(tmp.path());
    let group = FieldDef {
        fields: vec![
            FieldDef::new("name", "Name", "short-text"),
            FieldDef {
                fields: vec![
                    FieldDef::new("labels", "Labels", "ordered-list"),
                    FieldDef {
                        options: passcloud_core::Options {
                            choices: vec!["Read".into(), "Write".into()],
                            ..Default::default()
                        },
                        ..FieldDef::new("rights", "Rights", "multiple-choice")
                    },
                    FieldDef::new("enabled", "Enabled", "boolean"),
                ],
                ..FieldDef::new("details", "Details", "field-group")
            },
        ],
        ..FieldDef::new("profile", "Profile", "field-group")
    };
    let mut collection = Item::of_kind(ItemKind::Schema, "Nested values");
    collection.definition = Some(Box::new(Schema {
        id: "nested-values".into(),
        name: "Nested values".into(),
        version: 1,
        fields: vec![group],
        ..Default::default()
    }));
    app.put(collection);
    app.app.new_record("nested-values");
    app.fill("title", "Fixture").fill("f/profile/name", "Kept").go("add/f/profile/details/labels").press("enter");
    app.fill("f/profile/details/labels/0", "blue").go("f/profile/details/rights/=Write").typed(" ");
    app.go("f/profile/details/enabled").typed("  ").press("ctrl+s");

    assert_eq!(
        app.value("Fixture", "profile"),
        json!({"name": "Kept", "details": {"labels": ["blue"], "rights": ["Write"], "enabled": false}})
    );
}

#[test]
fn problems_are_shown_beside_their_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("database");
    ui.fill("f/port", "70000").press("ctrl+s");
    assert_eq!(ui.control("f/port").error.as_deref(), Some("Enter a port from 1 to 65535."));
    assert!(ui.control("f/port").live && ui.shows("Port: Enter a port"));
    ui.press("esc enter ctrl+n").pick("server").press("ctrl+s");
    assert_eq!(ui.control("f/hostname").error.as_deref(), Some("Required."));
    assert!(ui.app.session.as_ref().unwrap().items().is_empty());
}

#[test]
fn a_secret_stays_in_the_app_until_it_is_shown() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("database");
    ui.fill("f/database", "shop").go("f/password").press("ctrl+g ctrl+s");
    assert!(ui.control("f/password").filled && ui.control("f/password").value.is_empty());
    ui.go("f/tls").press("right right right right");
    assert_eq!(ui.control("f/tls").value, "Verify CA");
    assert!(ui.controls().iter().any(|c| c.key == "f/ca-certificate"), "shown when TLS verifies the CA");
    ui.press("right");
    assert!(!ui.controls().iter().any(|c| c.key == "f/ca-certificate"));
    ui.press("ctrl+s");
    let secret = ui.value("shop", "password").as_str().unwrap().to_owned();
    assert_eq!(secret.len(), 20);
    let hidden = |ui: &Ui| !ui.shows(serde_json::to_string(&secret).unwrap().trim_matches('"'));
    assert!(hidden(&ui));
    assert_eq!(ui.app.fields().iter().find(|f| f.id == "password").unwrap().lines, [crate::MASK]);
    ui.press("ctrl+e");
    assert!(hidden(&ui));
    // Leaving it alone keeps it.
    ui.fill("title", "Shop database").press("ctrl+s");
    assert_eq!(ui.value("Shop database", "password"), json!(secret));
    ui.press("ctrl+e").go("f/password").press("ctrl+o");
    assert!(!hidden(&ui) && ui.control("f/password").value == secret);
    ui.press("ctrl+o");
    assert!(hidden(&ui));
    ui.press("esc");

    ui.app.apply(Did::Field { id: "password".into(), op: crate::FieldOp::Reveal });
    assert!(!hidden(&ui));
    ui.app.apply(Did::Field { id: "password".into(), op: crate::FieldOp::Copy });
    assert_eq!(ui.copied(), secret);
    // Search never looks inside it.
    ui.press("esc esc esc").typed(&secret[..6]);
    assert!(!ui.titles().contains(&"Shop database".to_owned()));
}

#[test]
fn the_password_block_shows_and_the_filters_count_saved_or_not() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let reveal = || Did::Field { id: "password".into(), op: crate::FieldOp::Reveal };
    // Not saved yet.
    ui.typed("example.com");
    let secret = ui.app.password().unwrap().unwrap().to_string();
    let quoted = serde_json::to_string(&secret).unwrap();
    assert!(!ui.shows(&quoted));
    ui.app.apply(reveal());
    assert!(ui.shows(&quoted));
    ui.app.apply(reveal());
    assert!(!ui.shows(&quoted));
    // Saved.
    ui.press("ctrl+s esc");
    ui.app.apply(reveal());
    assert!(ui.shows(&quoted));
    ui.app.apply(reveal());
    assert!(!ui.shows(&quoted));

    // Nothing to narrow by until a record stands out from the rest.
    assert_eq!(ui.json()["vault"]["filters"], json!([]));
    ui.app.act(Action::Favorite);
    assert_eq!(
        ui.json()["vault"]["filters"],
        json!([
            {"query": "", "label": "all", "count": 1},
            {"query": "is:favorite", "label": "favorites", "count": 1},
        ])
    );
}

#[test]
fn the_app_icon_is_picked_in_settings_where_there_is_one() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.command("settings");
    assert!(!ui.shows("App icon"), "a terminal has no icon");
    ui.press("esc");

    ui.app.has_icon = true;
    ui.command("settings");
    let rows = ui.json()["vault"]["dialog"]["rows"].clone();
    let at = rows.as_array().unwrap().iter().position(|row| row["label"] == "App icon").unwrap();
    for _ in 0..at {
        ui.press("down");
    }
    ui.press("enter");
    let offered = ui.json()["vault"]["dialog"]["rows"].clone();
    assert_eq!(offered.as_array().unwrap().len(), 13);
    assert_eq!((offered[0]["icon"].as_str(), offered[0]["side"].as_str()), (Some("cloudLock"), Some("current")));
    ui.press("down enter");
    assert_eq!(ui.json()["appearance"]["icon"], "blockP");
    // It is in the vault, for the next time and the other devices.
    assert_eq!(ui_before_backup(tmp.path()).json()["appearance"]["icon"], "blockP");
}

#[test]
fn a_restricted_value_asks_for_the_master_password_again() {
    const MASTER: &str = "correct horse battery staple";
    let tmp = tempfile::tempdir().unwrap();
    let copied = Arc::new(Mutex::new(Vec::new()));
    let log = copied.clone();
    let copy = move |text: &str, _| {
        log.lock().unwrap().push(text.to_owned());
        Ok(())
    };
    let mut app = App::new(VaultStore::folder(tmp.path().join("vault")), Box::new(copy), Box::new(Nowhere));
    app.tick(NOW, 2027);
    let mut ui = Ui { app, copied, cleared: Arc::default() };
    let derive = |ui: &mut Ui| {
        assert!(ui.app.is_deriving());
        ui.app.derive();
        ui.app.tick(NOW, 2027);
    };
    ui.press("enter enter");
    for _ in 0..2 {
        ui.app.type_text(TextField::Master, MASTER);
        ui.press("enter");
    }
    derive(&mut ui);
    ui.press("esc");
    ui.make("ssh key", &[("f/comment", "laptop"), ("f/private-key", "PRIVATE-KEY-BODY")]);
    ui.app.reveal_field("private-key");
    assert!(ui.shows("Unlock again") && !ui.shows("PRIVATE-KEY-BODY"));
    ui.app.type_text(TextField::Form(0), "wrong horse battery staple");
    ui.press("enter");
    derive(&mut ui);
    assert!(ui.status().contains("not the master password") && !ui.shows("PRIVATE-KEY-BODY"));
    ui.app.reveal_field("private-key");
    ui.app.type_text(TextField::Form(0), MASTER);
    ui.press("enter");
    derive(&mut ui);
    assert!(ui.shows("PRIVATE-KEY-BODY"));
    // Verified for this record until another is chosen.
    ui.app.copy_field("private-key");
    assert_eq!(ui.copied(), "PRIVATE-KEY-BODY");
    ui.press("ctrl+e").go("f/private-key").press("ctrl+o");
    assert_eq!(ui.control("f/private-key").value, "PRIVATE-KEY-BODY", "verified already");
    ui.press("esc");
    ui.press("esc esc ctrl+n").pick("secure note").press("ctrl+s");
    ui.app.show_record(&ui.find("laptop").id);
    ui.press("ctrl+e").go("f/private-key").press("ctrl+o");
    assert!(ui.shows("Unlock again") && ui.control_under("f/private-key").value.is_empty());
    ui.app.type_text(TextField::Form(0), MASTER);
    ui.press("enter");
    derive(&mut ui);
    assert_eq!(ui.control("f/private-key").value, "PRIVATE-KEY-BODY");
}

#[test]
fn a_concealed_choice_is_concealed_in_the_editor_too() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "h.example.com")]);
    ui.command("add a field").pick("single choice");
    ui.fill("label", "Mood").fill("choices", "Grumpy").go("sensitivity").press("left left");
    assert_eq!(ui.control("sensitivity").value, "secret");
    ui.press("ctrl+s").go("f/mood").press("right ctrl+s");
    assert_eq!(ui.value("h.example.com", "mood"), "Grumpy");
    ui.press("ctrl+e");
    assert!(ui.control("f/mood").value.is_empty() && !ui.shows(r#""value":"Grumpy""#));
    ui.go("f/mood").press("ctrl+o");
    assert_eq!(ui.control("f/mood").value, "Grumpy");
}

#[test]
fn an_earlier_version_can_be_restored() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "old.example.com")]);
    ui.press("ctrl+e").fill("f/hostname", "new.example.com").press("ctrl+s");
    ui.command("earlier");
    assert!(ui.shows("changed hostname"), "{}", ui.json()["vault"]["dialog"]);
    ui.press("s");
    assert!(ui.shows("Put back the version"));
    ui.press("enter");
    assert_eq!(ui.value("old.example.com", "hostname"), "old.example.com");
    assert_eq!(ui.find("old.example.com").history.len(), 2);
}

#[test]
fn a_record_gets_fields_of_its_own() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "db.example.com")]);
    ui.command("add a field").pick("short text");
    ui.fill("label", "Rack").press("ctrl+s");
    assert_eq!(ui.control("custom/rack").label, "Rack");
    ui.fill("f/rack", "B4").press("ctrl+s");
    assert_eq!(ui.value("db.example.com", "rack"), "B4");
    let fields = &ui.json()["vault"]["item"]["fields"];
    assert_eq!((fields[1]["section"].as_str(), fields[1]["label"].as_str()), (Some("Custom fields"), Some("Rack")));

    // A secret of its own stays hidden.
    ui.press("ctrl+e").go("custom/add").press("enter").pick("pin");
    ui.fill("label", "Door").press("ctrl+s").fill("f/door", "4711").press("ctrl+s");
    assert!(!ui.shows("4711"));

    // Renaming keeps the value; removing takes it.
    ui.press("ctrl+e").go("custom/rack").press("ctrl+e");
    ui.fill("label", "Cabinet").press("ctrl+s ctrl+s");
    assert_eq!(ui.find("db.example.com").custom[0].label, "Cabinet");
    assert_eq!(ui.value("db.example.com", "rack"), "B4");
    ui.press("ctrl+e").go("custom/rack").press("ctrl+d ctrl+s");
    let item = ui.find("db.example.com");
    assert!(item.value("rack").is_none() && item.custom.len() == 1);
}

#[test]
fn a_collection_is_built_used_exported_and_imported() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path().join("v").as_path());
    ui.command("collections").pick("new collection");
    ui.fill("name", "Boat").fill("title", "{Name}");
    ui.go("add/section").press("enter").typed("Mooring");
    let field = |ui: &mut Ui, kind: &str, label: &str| {
        ui.go("add/field").press("enter").pick(kind);
        ui.fill("label", label);
    };
    field(&mut ui, "short text", "Name");
    ui.go("required").press("enter ctrl+s");
    field(&mut ui, "single choice", "Kind");
    ui.fill("choices", "Sail").press("enter").typed("Motor");
    ui.press("ctrl+s");
    field(&mut ui, "integer", "Sails");
    ui.go("shown").press("right").go("shown/field").press("enter").pick("kind");
    ui.go("shown/value").press("enter").pick("sail");
    ui.go("section").press("right").press("ctrl+s");
    field(&mut ui, "decimal", "Length");
    ui.press("ctrl+s");
    field(&mut ui, "formula", "Berth fee");
    ui.fill("formula", "{length} * 3").press("ctrl+s");
    field(&mut ui, "record reference", "Owner");
    ui.go("targets").press("enter").pick("identity").press("esc ctrl+s");
    ui.press("ctrl+s");
    assert!(ui.app.dialog.is_none(), "{}", ui.json()["vault"]["dialog"]);
    assert_eq!(ui.status(), "Saved the Boat collection.");

    let schema = ui.app.session.as_ref().unwrap().custom_schemas()[0].clone();
    assert_eq!(schema.title, "{name}");
    assert_eq!(schema.fields.len(), 6);
    assert_eq!(schema.field("sails").unwrap().section, "section");

    ui.press("ctrl+n").pick("boat");
    ui.fill("f/name", "Gull");
    assert!(!ui.controls().iter().any(|c| c.key == "f/sails"));
    ui.go("f/kind").press("right");
    ui.fill("f/sails", "2").fill("f/length", "10");
    assert_eq!(ui.control("f/berth-fee").value, "30");
    ui.press("ctrl+s");
    assert_eq!(ui.value("Gull", "sails"), 2);
    assert!(ui.shows("\"30\""));

    // Not deletable while it has records.
    ui.command("collections").pick("boat").pick("delete");
    assert!(ui.status().contains("1 record is still in Boat"), "{}", ui.status());

    // Editing keeps its ID and raises its version.
    ui.command("collections").pick("boat").pick("edit");
    ui.fill("name", "Vessel").press("ctrl+s");
    let edited = ui.app.session.as_ref().unwrap().custom_schemas()[0].clone();
    assert_eq!((edited.id.as_str(), edited.version), (schema.id.as_str(), 2));

    let file = tmp.path().join("boat.json");
    ui.command("collections").pick("vessel").pick("export");
    ui.app.type_text(TextField::Form(0), file.to_str().unwrap());
    ui.press("enter");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Berth fee") && !text.contains("Gull"), "{text}");

    let mut other = self::ui(tmp.path().join("other").as_path());
    other.command("import a collection");
    other.app.type_text(TextField::Form(0), file.to_str().unwrap());
    other.press("enter");
    assert_eq!(other.app.session.as_ref().unwrap().custom_schemas()[0].fields, edited.fields);
    assert!(other.shows("Collection Vessel"));
}

#[test]
fn a_folder_path_creates_and_reuses_nested_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = ui(tmp.path());
    app.command("new folder").fill("name", "GRAYBOX//Foodland").press("ctrl+s");
    assert!(app.shows("cannot contain empty"));
    assert!(app.app.session.as_ref().unwrap().folders().is_empty());
    app.fill("name", "GRAYBOX/Foodland").press("ctrl+s");
    assert_eq!(app.json()["vault"]["scope"]["label"], "Folder: GRAYBOX/Foodland");
    app.command("folders").pick("all records");
    app.command("new folder").fill("name", "GRAYBOX/Other").press("ctrl+s");

    let reopened = ui(tmp.path());
    let session = reopened.app.session.as_ref().unwrap();
    assert_eq!(session.folders().len(), 3);
    for name in ["Foodland", "Other"] {
        let leaf = session.folders().into_iter().find(|f| f.title == name).unwrap();
        assert_eq!(crate::organize::folder_label(session, &leaf.id), format!("GRAYBOX/{name}"));
    }
}

#[test]
fn creating_a_private_repository_requires_a_valid_destination_and_confirmation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.command("sync").pick("create a private");
    for address in ["https://github.com/alice/vault", "--public/vault", "alice/../vault"] {
        ui.typed(address).press("enter");
        assert!(ui.shows("Enter a GitHub owner and repository name"));
        assert!(ui.app.job.is_none());
        ui.press("ctrl+u");
    }

    ui.typed("alice/vault").press("enter");
    assert!(ui.shows("Create github.com/alice/vault and upload this encrypted vault?"));
    ui.press("esc");
    assert!(ui.app.job.is_none());
    assert!(!tmp.path().join(".git").exists());

    ui.command("sync").pick("create a private").typed("alice/vault").press("enter enter");
    assert!(matches!(
        ui.app.job.as_ref(),
        Some((crate::sharing::Job::CreateGithub { name }, None)) if name == "alice/vault"
    ));
}

#[test]
fn record_and_field_context_actions_use_the_clicked_record() {
    use crate::did::ContextTarget;

    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.keep("Alpha", "alice", "alpha-test-password");
    ui.keep("Beta", "bob", "beta-test-password");
    let alpha = ui.find("Alpha").id.to_string();
    ui.app.apply(Did::Context { target: ContextTarget::Row { id: alpha } });
    assert_eq!(ui.dialog_title(), "Alpha");
    assert!(!ui.shows("alpha-test-password"));
    let choose = |ui: &mut Ui, label: &str| {
        let at = ui.lines().iter().position(|row| row.0 == label).unwrap();
        ui.app.apply(Did::Point { at });
        ui.press("enter");
    };
    choose(&mut ui, "Copy password");
    assert_eq!(ui.copied(), "alpha-test-password");

    ui.app.apply(Did::Context { target: ContextTarget::Field { id: "username".into() } });
    choose(&mut ui, "Copy field");
    assert_eq!(ui.copied(), "alice");
}

#[test]
fn a_phone_conceals_temporary_results_and_editor_values_without_discarding_edits() {
    const PASSWORD: &str = "mobile-password-fixture";
    const TOKEN: &str = "mobile-secondary-fixture";
    const CHANGED: &str = "edited-secondary-fixture";

    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.touch = true;
    ui.keep("Phone fixture", "", PASSWORD);
    let mut record = ui.find("Phone fixture");
    record.custom.push(FieldDef::new("secondary", "Secondary", "password"));
    record.set_value("secondary", Some(FieldValue::stored(TOKEN)));
    let id = ui.put(record);
    ui.app.show_record(&id);

    ui.app.apply(Did::Field { id: "secondary".into(), op: crate::FieldOp::Focus });
    ui.app.act(Action::Reveal);
    assert!(ui.shows(PASSWORD) && !ui.shows(TOKEN), "the password button targets the login password");
    ui.app.reveal_field("secondary");
    assert!(ui.shows(TOKEN));
    ui.app.act(Action::Magnify);
    assert_eq!(ui.json()["vault"]["dialog"]["kind"], "show");
    ui.app.conceal_on_background();
    assert!(ui.json()["vault"]["dialog"].is_null());
    assert!(ui.app.session.is_some() && !ui.shows(PASSWORD) && !ui.shows(TOKEN));

    ui.app.act(Action::Actions);
    ui.pick("field visibility").pick("password").pick("always show");
    ui.app.conceal_on_background();
    assert!(ui.shows(PASSWORD));
    ui.app.act(Action::Reveal);
    ui.app.conceal_on_background();
    assert!(!ui.shows(PASSWORD), "an explicit Hide survives resuming");

    ui.app.act(Action::Edit);
    ui.go("f/secondary").press("ctrl+o").fill("f/secondary", CHANGED);
    let rev = ui.control("f/secondary").rev;
    assert_eq!(ui.control("f/secondary").value, CHANGED);
    ui.app.conceal_on_background();
    let concealed = ui.control("f/secondary");
    assert!(concealed.value.is_empty() && concealed.rev > rev);
    ui.press("ctrl+s");
    assert_eq!(ui.value("Phone fixture", "secondary"), json!(CHANGED));
}

#[test]
fn a_file_picker_result_is_ignored_after_the_vault_locks() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let file = tmp.path().join("accounts.csv");
    std::fs::write(&file, "title,password\nFixture,synthetic\n").unwrap();

    ui.app.lock_now();
    ui.app.use_file(Action::Import, &file);
    assert!(ui.app.dialog.is_none());
    assert!(ui.app.session.is_none());
}

#[test]
fn a_finished_share_marks_only_its_own_vault_as_backed_up() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut a = ui_before_backup(first.path());
    let mut b = ui_before_backup(second.path());
    let owner = a.app.take_export_vault().unwrap();
    b.app.backup_saved(&owner);
    assert!(!b.app.session.as_ref().unwrap().settings().profile_saved);
    a.app.backup_saved(&owner);
    assert!(a.app.session.as_ref().unwrap().settings().profile_saved);
}

#[test]
fn themes_preview_without_saving_and_gogh_links_persist() {
    use passcloud_core::ColorTheme;

    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let choose = |ui: &mut Ui| {
        ui.app.act(Action::Settings);
        let settings = ui.json();
        let rows = settings["vault"]["dialog"]["rows"].as_array().unwrap();
        let at = rows.iter().position(|row| row["label"] == "Color theme").unwrap();
        ui.app.apply(Did::Point { at });
        ui.press("enter");
    };
    choose(&mut ui);
    ui.press("down");
    assert_eq!(ui.app.preview_appearance().theme, ColorTheme::DosBios);
    ui.press("esc");
    assert_eq!(ui.app.preview_appearance().theme, ColorTheme::Passcloud);
    choose(&mut ui);
    ui.typed("https://GOGH.website/1984-dark/?ref=share#palette");
    let imported = ColorTheme::Gogh { gogh: "1984-dark".into() };
    assert_eq!(ui.app.preview_appearance().theme, imported);
    ui.press("enter");
    assert_eq!(ui.app.session.as_ref().unwrap().appearance().theme, imported);
    let mut reopened = self::ui(tmp.path());
    assert_eq!(reopened.app.preview_appearance().theme, imported);
    choose(&mut reopened);
    reopened.typed("https://gogh.website.example.com/1984-light/").press("enter esc");
    assert_eq!(reopened.app.preview_appearance().theme, imported);
    choose(&mut reopened);
    reopened.typed("LIGHT 1984");
    assert_eq!(reopened.lines().iter().map(|(label, ..)| label.as_str()).collect::<Vec<_>>(), ["1984 Light"]);
    reopened.press("enter");
    choose(&mut reopened);
    assert!(reopened.lines().iter().any(|(label, ..)| label == "1984 Dark"));
    assert!(reopened.lines().iter().any(|(label, ..)| label == "1984 Light"));
    assert_eq!(serde_json::from_str::<ColorTheme>("\"solarized\"").unwrap(), ColorTheme::Passcloud);
}

#[test]
fn header_and_themes_save_and_removed_themes_stay_gone() {
    use passcloud_core::{ColorTheme, HeaderStyle};

    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.act(Action::Settings);
    let rows = ui.json()["vault"]["dialog"]["rows"].as_array().unwrap().clone();
    let at = rows.iter().position(|row| row["label"] == "Header").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter down enter");
    assert_eq!(ui.app.session.as_ref().unwrap().appearance().header, HeaderStyle::Compact);
    let reopened = self::ui(tmp.path());
    assert_eq!(reopened.app.preview_appearance().header, HeaderStyle::Compact);

    ui.app.act(Action::Settings);
    let rows = ui.json()["vault"]["dialog"]["rows"].as_array().unwrap().clone();
    let at = rows.iter().position(|row| row["label"] == "Color theme").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter");
    ui.typed("https://gogh.website/1984-dark/");
    ui.press("enter");
    assert!(ui.app.session.as_ref().unwrap().settings().installed_themes.contains("1984-dark"));
    ui.app.act(Action::Settings);
    let rows = ui.json()["vault"]["dialog"]["rows"].as_array().unwrap().clone();
    let at = rows.iter().position(|row| row["label"] == "Color theme").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter");
    let lines = ui.lines();
    let theme_at = lines.iter().position(|(label, ..)| label == "1984 Dark").unwrap();
    if let Some(Dialog::Pick(picker)) = &mut ui.app.dialog {
        picker.pick = theme_at;
    }
    ui.press("d");
    let settings = ui.app.session.as_ref().unwrap().settings();
    assert!(!settings.installed_themes.contains("1984-dark"));
    assert_eq!(settings.theme, ColorTheme::Passcloud);

    ui.app.act(Action::Settings);
    let rows = ui.json()["vault"]["dialog"]["rows"].as_array().unwrap().clone();
    let at = rows.iter().position(|row| row["label"] == "Color theme").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter");
    let lines = ui.lines();
    let theme_at = lines.iter().position(|(label, ..)| label == "New theme").unwrap();
    if let Some(Dialog::Pick(picker)) = &mut ui.app.dialog {
        picker.pick = theme_at;
    }
    ui.press("enter");
    for value in ["Night", "#101010", "#f0f0f0", "#ff00ff"].into_iter().chain(std::iter::repeat_n("#336699", 16)) {
        ui.typed(value).press("enter");
    }
    let settings = ui.app.session.as_ref().unwrap().settings();
    assert_eq!(settings.theme, ColorTheme::Custom { custom: "night".into() });
    assert_eq!(settings.custom_themes["night"].background, "#101010");
}

#[test]
fn password_click_copies_with_the_saved_timeout_and_only_flashes_for_one_second() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    const SECRET: &str = "temporary-fixture-password";
    ui.keep("Example", "", SECRET);
    let id = ui.find("Example").id;
    ui.app.show_record(&id);
    for (label, seconds) in
        [("30 seconds", 30), ("60 seconds", 60), ("120 seconds", 120), ("240 seconds", 240), ("never", 0)]
    {
        ui.app.act(Action::Settings);
        let settings = ui.json();
        let at = settings["vault"]["dialog"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["label"] == "Clear clipboard after")
            .unwrap();
        ui.app.apply(Did::Point { at });
        ui.press("enter").pick(label).press("esc");
        let now = ui.app.now_ms();
        ui.app.act(Action::FlashPassword);
        assert_eq!(ui.copied(), SECRET);
        assert_eq!(ui.cleared.lock().unwrap().last().copied(), Some(seconds));
        ui.app.tick(now + 999, 2027);
        assert!(ui.shows(SECRET));
        assert!(ui.app.tick(now + 1000, 2027));
        assert!(!ui.shows(SECRET));
    }
    assert_eq!(self::ui(tmp.path()).app.clipboard_seconds(), 0);
}

#[test]
fn a_login_password_can_stay_visible_and_be_hidden_without_changing_the_setting() {
    use crate::did::ContextTarget;

    const VALUE: &str = "cobalt-meadow-test-secret";
    let tmp = tempfile::tempdir().unwrap();
    let mut app = ui(tmp.path());
    app.keep("Always visible", "some-user", VALUE);
    let record = app.find("Always visible").id;
    app.app.show_record(&record);
    assert!(!app.shows(VALUE));

    app.app.apply(Did::Context { target: ContextTarget::Password });
    let at = app.lines().iter().position(|(label, ..)| label == "Field visibility…").unwrap();
    app.app.apply(Did::Point { at });
    app.press("enter").pick("always show");
    assert_eq!(app.json()["vault"]["item"]["value"], VALUE);
    app.app.apply(Did::Context { target: ContextTarget::Password });
    let at = app.lines().iter().position(|(label, ..)| label == "Hide password").unwrap();
    app.app.apply(Did::Point { at });
    app.press("enter");
    assert!(!app.shows(VALUE));
    app.app.act(Action::Reveal);
    assert!(app.shows(VALUE));
    assert!(!app.search(VALUE).iter().any(|title| title == "Always visible"));

    let mut reopened = ui(tmp.path());
    reopened.app.show_record(&record);
    assert_eq!(reopened.json()["vault"]["item"]["value"], VALUE);
    reopened.app.act(Action::Actions);
    reopened.pick("field visibility").pick("password").pick("use default");
    assert!(!reopened.shows(VALUE));
    reopened.app.lock_now();
    assert!(reopened.json()["vault"].is_null());
}

#[test]
fn visibility_overrides_a_custom_fields_display_without_changing_its_permissions() {
    use passcloud_core::{FieldVisibility, Sensitivity};

    const VALUE: &str = "fictional-shared-secret-42";
    let tmp = tempfile::tempdir().unwrap();
    let mut app = ui(tmp.path());
    app.make("server", &[("f/hostname", "host.example.com")]);
    app.command("add a field").pick("password");
    app.fill("label", "Service secret").go("visibility").press("enter").pick("always show");
    app.press("ctrl+s").fill("f/service-secret", VALUE).press("ctrl+s");
    assert!(app.shows(VALUE));
    app.app.act(Action::Actions);
    app.pick("field visibility").pick("service secret").pick("hide until shown");
    assert!(!app.shows(VALUE));
    app.app.reveal_field("service-secret");
    assert!(app.shows(VALUE));
    app.app.act(Action::Actions);
    app.pick("field visibility").pick("service secret").pick("use default");
    assert!(app.shows(VALUE));
    let mut record = app.find("host.example.com");
    let def = record.custom.iter_mut().find(|def| def.id == "service-secret").unwrap();
    assert_eq!(def.visibility, FieldVisibility::AlwaysShow);
    assert!(def.is_secret() && !def.searchable());

    def.copyable = Some(false);
    def.sensitivity = Some(Sensitivity::Restricted);
    assert!(app.app.store(record));
    assert!(!app.shows(VALUE));
    app.app.reveal_field("service-secret");
    assert!(app.shows("Unlock again") && !app.shows(VALUE));
    app.press("esc");
    app.app.copy_field("service-secret");
    assert!(app.copied().is_empty());
}

#[test]
fn a_derived_password_is_shown_without_saving_its_value() {
    const SITE: &str = "example.com";
    let tmp = tempfile::tempdir().unwrap();
    let mut app = ui(tmp.path());
    app.typed(SITE).press("ctrl+s");
    let record = app.find(SITE);
    assert!(matches!(record.password(), Some(FieldValue::Derived { .. })));
    app.app.show_record(&record.id);
    app.app.act(Action::Actions);
    app.pick("field visibility").pick("password").pick("always show");
    let made = app.app.password().unwrap().unwrap();
    assert_eq!(app.json()["vault"]["item"]["value"], made.as_str());
    assert!(matches!(app.find(SITE).password(), Some(FieldValue::Derived { .. })));
    assert!(!serde_json::to_string(&app.find(SITE)).unwrap().contains(made.as_str()));
}

#[test]
fn folder_context_cancel_returns_to_the_picker_and_delete_names_the_destination() {
    use crate::did::ContextTarget;

    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.command("new folder").fill("name", "Work/Servers/Production").press("ctrl+s");
    ui.command("folders");
    let rows = ui.lines();
    let tree: Vec<_> = rows.iter().filter(|row| row.2 == "Folders").take(3).map(|row| row.0.as_str()).collect();
    assert_eq!(tree, ["Work", "\u{a0}\u{a0}↳ Servers", "\u{a0}\u{a0}\u{a0}\u{a0}↳ Production"]);
    ui.typed("Work/Servers");
    assert_eq!(
        ui.lines().iter().map(|row| row.0.clone()).collect::<Vec<_>>(),
        ["Work/Servers", "Work/Servers/Production"]
    );
    let context = |ui: &mut Ui| ui.app.apply(Did::Context { target: ContextTarget::Folder { at: 0 } });
    context(&mut ui);
    assert_eq!(ui.dialog_title(), "Work/Servers");
    ui.press("esc");
    assert_eq!(ui.dialog_title(), "Folders");
    assert_eq!(ui.lines()[0].0, "Work/Servers");
    context(&mut ui);
    let at = ui.lines().iter().position(|row| row.0 == "Delete folder…").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter");
    assert!(ui.shows("Its records and subfolders move to Work."));
    ui.press("esc");
    assert_eq!(ui.app.session.as_ref().unwrap().folders().len(), 3);
}

#[test]
fn new_entries_inherit_the_active_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.command("new folder").fill("name", "Work/Logins").press("ctrl+s");
    let Scope::Folder(folder) = ui.app.scope.clone() else { panic!("expected folder") };
    ui.app.type_text(TextField::Prompt, "example.com");
    ui.press("ctrl+s");
    assert_eq!(ui.find("example.com").folder.as_ref(), Some(&folder));
    ui.keep("Saved login", "me", "example-only-password");
    assert_eq!(ui.find("Saved login").folder.as_ref(), Some(&folder));
    ui.make("server", &[("f/hostname", "host.example.test")]);
    assert_eq!(ui.find("host.example.test").folder.as_ref(), Some(&folder));
}

#[test]
fn folder_manager_moves_two_records_into_a_subfolder() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "alpha.example.test")]);
    ui.make("server", &[("f/hostname", "beta.example.test")]);
    ui.command("new folder").fill("name", "Work/Servers").press("ctrl+s");
    ui.command("folders").pick("manage folders").pick("collapse work");
    let Some(Dialog::Pick(picker)) = &ui.app.dialog else { panic!("folder manager closed") };
    assert!(!picker.lines(&ui.app).iter().any(|line| line.label == "Work/Servers"));
    ui.press("ctrl+u").pick("expand work");
    ui.press("ctrl+u").pick("move multiple records");
    ui.pick("alpha").press("ctrl+u").pick("beta").press("ctrl+u").pick("choose destination").pick("servers");
    assert_eq!(ui.status(), "Moved 2 records.");
    let a = ui.find("alpha.example.test");
    let b = ui.find("beta.example.test");
    assert_eq!(a.folder, b.folder);
    let session = ui.app.session.as_ref().unwrap();
    assert_eq!(crate::organize::folder_label(session, &a.folder.unwrap()), "Work/Servers");
}

#[test]
fn folders_hold_records_and_give_them_back() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "a.example.com")]);
    ui.command("new folder").fill("name", "Work").press("ctrl+s");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Work");
    assert!(ui.titles().is_empty());
    ui.command("new folder").fill("name", "Servers").press("ctrl+s");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Work/Servers");
    ui.command("folders").pick("all records");
    ui.command("move to folder").pick("servers");
    assert!(ui.status().contains("to Work/Servers"), "{}", ui.status());
    // A folder lists what its folders hold.
    ui.command("folders").pick("work");
    assert_eq!(ui.titles(), ["a.example.com"]);
    ui.press("esc esc esc").typed("folder:serv");
    assert_eq!(ui.titles(), ["a.example.com"]);
    ui.command("folders").pick("servers").command("delete this folder").press("enter");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Work");
    assert_eq!(ui.titles(), ["a.example.com"]);
    let session = ui.app.session.as_ref().unwrap();
    assert_eq!(session.folders().len(), 1);
    assert_eq!(ui.find("a.example.com").folder, Some(session.folders()[0].id.clone()));
}

#[test]
fn records_are_pinned_archived_trashed_restored_and_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "b.example.com")]);
    ui.make("server", &[("f/hostname", "c.example.com")]);
    ui.press("esc up").command("pin");
    let pinned = ui.app.rows().into_iter().next().unwrap();
    assert_eq!((pinned.group.as_str(), pinned.title.as_str()), ("Pinned", "b.example.com"));
    ui.command("archive, or not");
    assert_eq!(ui.titles(), ["c.example.com"]);
    ui.command("folders").pick("archive");
    assert_eq!(ui.titles(), ["b.example.com"]);
    ui.command("archive, or not").press("esc esc");
    assert_eq!(ui.titles().len(), 2);

    ui.command("delete");
    assert!(ui.status().ends_with("to the trash."), "{}", ui.status());
    assert_eq!(ui.titles().len(), 1);
    ui.command("folders").pick("trash");
    assert_eq!(ui.titles(), ["b.example.com"]);
    assert!(!ui.app.can(Action::Edit));
    ui.command("restore from trash");
    assert_eq!(ui.titles().len(), 2);
    assert!(ui.app.scope == Scope::All && ui.find("b.example.com").trashed.is_none());

    ui.command("delete").command("folders").pick("trash").command("delete forever");
    assert!(ui.shows("cannot be made again"));
    ui.press("enter");
    assert!(ui.app.session.as_ref().unwrap().trashed().is_empty());
}

#[test]
fn a_search_is_saved_as_a_table_of_chosen_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "a.example.com"), ("f/os", "Debian"), ("tags", "work")]);
    ui.make("server", &[("f/hostname", "b.example.com"), ("f/os", "Alpine"), ("tags", "work")]);
    ui.make("secure note", &[("f/title", "shopping")]);
    ui.press("esc esc").typed("type:server").command("save search as a view");
    ui.fill("name", "Servers");
    ui.go("layout").press("right");
    ui.go("column/os").press("enter").go("column/updated").press("enter").go("group").press("left ctrl+s");
    assert!(ui.app.dialog.is_none(), "{}", ui.json()["vault"]["dialog"]);
    let vault = &ui.json()["vault"];
    assert_eq!(vault["scope"]["label"], "View: Servers");
    assert_eq!(vault["columns"], json!(["Title", "Type", "Operating system"]));
    assert_eq!(vault["rows"][0]["cells"], json!(["a.example.com", "Server", "Debian"]));
    assert_eq!(vault["rows"].as_array().unwrap().len(), 2);

    ui.press("esc esc");
    assert_eq!(ui.titles().len(), 3);
    ui.command("saved views").pick("servers");
    assert_eq!((ui.titles().len(), ui.app.prompt.text()), (2, "type:server"));
    ui.command("delete this view").press("enter");
    assert!(ui.app.view.is_none() && ui.app.session.as_ref().unwrap().views().is_empty());
}

#[test]
fn related_records_are_shown_at_both_ends() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("ssh key", &[("f/comment", "deploy")]);
    ui.press("ctrl+n").pick("server").fill("f/hostname", "web.example.com");
    ui.go("f/ssh-keys").press("enter").pick("deploy").press("esc ctrl+s");
    let key = ui.find("deploy");
    assert_eq!(ui.value("web.example.com", "ssh-keys"), json!([key.id.to_string()]));
    let fields = &ui.json()["vault"]["item"]["fields"];
    assert_eq!(fields[1]["links"][0]["title"], "deploy");
    // Enter on the link opens the other record, which names this one back.
    ui.press("esc esc tab tab down enter");
    assert_eq!(ui.app.focus, Focus::Recipe);
    let item = &ui.json()["vault"]["item"];
    assert_eq!(
        (item["title"].as_str(), item["referrers"][0]["title"].as_str()),
        (Some("deploy"), Some("web.example.com"))
    );
    assert_eq!(item["referrers"][0]["side"], "SSH keys");
    let back = item["referrers"][0]["id"].as_str().unwrap().to_owned();
    ui.app.apply(Did::Open { id: back });
    assert_eq!(ui.json()["vault"]["item"]["title"], "web.example.com");
}

#[test]
fn a_one_time_code_is_copied_and_counts_down() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("two-factor");
    ui.fill("f/issuer", "Acme").go("f/type").press("right");
    ui.fill("f/secret", "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").press("ctrl+s");
    assert!(!ui.shows("GEZDGNBV"));
    let line = |ui: &Ui| ui.app.fields().into_iter().find(|f| f.id == "secret").unwrap().lines[0].clone();
    assert_eq!(line(&ui), "••• ••• · 30s left");
    assert!(ui.app.tick(NOW + 1000, 2027), "the countdown moved");
    assert_eq!(line(&ui), "••• ••• · 29s left");
    ui.app.copy_field("secret");
    assert!(ui.copied().len() == 6 && ui.copied().bytes().all(|b| b.is_ascii_digit()));
}

// ── Search, actions, codes, generators, health, import, export and vaults ──────────────

/// An app over the vaults of a device kept in `dir`, unlocked on the default one.
fn device_ui(dir: &Path) -> Ui {
    let home = dir.join("data/default");
    let mut ui = ui(&home);
    let folders = Folders::in_dirs(home, dir.join("data"), dir.join("state"));
    ui.app.set_device(Box::new(folders));
    ui.app.lock_now();
    ui.app.unlock(keys());
    ui.app.dialog = None;
    ui
}

fn keys() -> Keys {
    Keys::from_bytes(setup().profile.profile_id, [7; 64], [7; 32])
}

impl Ui {
    /// A login whose password is kept, made by the form.
    fn keep(&mut self, title: &str, login: &str, secret: &str) -> &mut Self {
        self.command("keep a secret");
        self.press("ctrl+u").typed(title).press("enter").typed(login).press("enter").typed(secret).press("enter");
        assert!(self.app.dialog.is_none(), "not kept: {}", self.json()["vault"]["dialog"]);
        self
    }

    /// Searches from the start.
    fn search(&mut self, text: &str) -> Vec<String> {
        self.app.dialog = None;
        self.app.type_text(TextField::Prompt, text);
        self.titles()
    }

    /// The lines of the open list, as `(label, side, group)`.
    fn lines(&self) -> Vec<(String, String, String)> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let rows = self.json()["vault"]["dialog"]["rows"].as_array().cloned().unwrap_or_default();
        rows.iter().map(|r| (text(&r["label"]), text(&r["side"]), text(&r["group"]))).collect()
    }

    /// Moves the list to the first line whose group starts so.
    fn point_group(&mut self, group: &str) -> &mut Self {
        let at = self.lines().iter().position(|(.., g)| g.starts_with(group));
        let at = at.unwrap_or_else(|| panic!("no {group} in {:?}", self.lines()));
        self.app.apply(Did::Point { at });
        self
    }

    fn set(&mut self, key: &str, value: &str) -> &mut Self {
        self.app.apply(Did::Control { key: key.into(), op: Op::Set(value.into()) });
        self
    }

    fn dialog_title(&self) -> String {
        self.json()["vault"]["dialog"]["title"].as_str().unwrap_or_default().to_owned()
    }
}

#[test]
fn the_search_takes_filters_and_puts_what_is_used_first() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = device_ui(tmp.path());
    ui.keep("alpha example", "a", "first-password");
    ui.app.act(Action::Edit);
    ui.fill("tags", "work").press("ctrl+s");
    ui.keep("beta example", "b", "second-password");
    ui.make("secure note", &[("f/title", "some example note")]);

    assert_eq!(ui.search("#work"), ["alpha example"]);
    assert_eq!(ui.search("is:kept"), ["alpha example", "beta example"]);
    assert_eq!(ui.search("type:secure-note"), ["some example note"]);
    // A secret value is never searched.
    assert!(!ui.search("second-password").contains(&"beta example".to_owned()));
    // Ranked by use, in no groups.
    assert_eq!(ui.search("example"), ["alpha example", "beta example", "some example note"]);
    assert!(ui.json()["vault"]["rows"].as_array().unwrap().iter().all(|row| row["group"] == ""));
    ui.search("beta");
    ui.press("enter enter");
    assert_eq!(ui.search("example")[0], "beta example");

    // The log is kept on this device, sealed, and apart from the vault.
    let state = tmp.path().join("state/local");
    let folder = std::fs::read_dir(&state).unwrap().next().unwrap().unwrap().path();
    let sealed = std::fs::read_to_string(folder.join("usage")).unwrap();
    let id = ui.find("beta example").id.to_string();
    assert!(!sealed.contains(&id) && !sealed.contains("second-password"));
    let vault: Vec<_> = std::fs::read_dir(tmp.path().join("data/default")).unwrap().flatten().collect();
    assert!(vault.iter().all(|entry| entry.file_name() != "usage"), "{vault:?}");

    // Another run on the same device ranks the same.
    let mut again = device_ui(tmp.path());
    assert_eq!(again.search("example")[0], "beta example");
    // And a long list puts what is used on top.
    for n in 0..6 {
        again.keep(&format!("extra {n}"), "", "x-password-x");
    }
    again.search("");
    let rows = &again.json()["vault"]["rows"];
    assert_eq!((rows[0]["group"].as_str(), rows[0]["title"].as_str()), (Some("Recent"), Some("beta example")));
}

#[test]
fn enter_and_the_shortcuts_act_on_a_record_and_enter_can_be_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.keep("GitHub", "spencer", "correct-kept-password");
    ui.app.act(Action::Edit);
    ui.fill("f/totp", "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    ui.go("add/f/websites").press("enter").typed("https://github.com/login").press("ctrl+s");

    ui.search("github");
    ui.press("enter");
    assert_eq!(ui.copied(), "correct-kept-password");
    ui.press("alt+u");
    assert_eq!(ui.copied(), "spencer");
    ui.press("alt+t");
    assert!(ui.copied().len() == 6 && ui.copied().bytes().all(|b| b.is_ascii_digit()));
    ui.press("alt+p");
    assert_eq!(ui.copied(), "correct-kept-password");
    ui.press("alt+o");
    assert_eq!(ui.app.wants_open.take().as_deref(), Some("https://github.com/login"));
    ui.press("alt+f").pick("username");
    assert_eq!(ui.copied(), "spencer");
    ui.press("shift+enter");
    assert_eq!(ui.app.focus, Focus::Recipe);

    // The menu lists the rest, and nothing these apps cannot do.
    ui.press("alt+a");
    let labels: Vec<String> = ui.lines().into_iter().map(|line| line.0).collect();
    assert_eq!(labels[0], "Copy password");
    for wanted in ["Copy one-time code", "Copy username", "Open website", "Choose what enter does…"] {
        assert!(labels.iter().any(|l| l == wanted), "{wanted} in {labels:?}");
    }
    assert!(!labels.iter().any(|l| l == "Fill into the page"), "there is no page");
    ui.pick("choose what").pick("copy one-time");
    ui.press("esc esc");
    ui.search("github");
    let hint = &ui.json()["vault"]["hints"][0];
    assert_eq!((hint["key"].as_str(), hint["label"].as_str()), (Some("enter"), Some("copy one-time code")));
    ui.press("enter");
    assert_eq!(ui.copied().len(), 6);
    // A field asked for wins over the default.
    ui.search("github password");
    ui.press("enter");
    assert_eq!(ui.copied(), "correct-kept-password");

    // Back to the usual, and in a browser the usual for a login is to fill it.
    ui.press("alt+a").pick("choose what").pick("the usual");
    ui.app.can_fill = true;
    ui.app.start_search = Some("github.com".into());
    ui.search("github");
    ui.press("enter");
    let fill: Value = serde_json::from_str(&ui.app.wants_fill.take().unwrap()).unwrap();
    assert_eq!(fill["origin"], "https://github.com");
    let values = &fill["values"];
    assert_eq!(
        (values["username"].as_str(), values["current-password"].as_str()),
        (Some("spencer"), Some("correct-kept-password"))
    );
    assert_eq!(values["one-time-code"].as_str().map(str::len), Some(6));
}

#[test]
fn one_time_codes_are_pasted_in_count_down_and_move_on() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.keep("Counter", "me", "some-password-here");
    ui.app.act(Action::Edit);
    ui.fill("f/totp", "not a secret!").press("ctrl+s");
    assert!(ui.control("f/totp").error.unwrap().contains("otpauth"));
    let uri = "otpauth://hotp/Acme:me?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=1";
    ui.fill("f/totp", uri).press("ctrl+s");
    assert!(!ui.shows("GEZDGNBV"));
    // RFC 4226: counters 1 and 2.
    ui.press("alt+t");
    assert_eq!(ui.copied(), "287082");
    ui.press("alt+t");
    assert_eq!(ui.copied(), "359152");
    assert!(ui.value("Counter", "totp").as_str().unwrap().ends_with("counter=3"));

    ui.keep("Timed", "me", "another-password-here");
    ui.app.act(Action::Edit);
    ui.fill("f/totp", "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").press("ctrl+s");
    ui.app.tick(NOW + 12_000, 2027);
    let line = |ui: &Ui| ui.app.fields().into_iter().find(|f| f.id == "totp").unwrap().lines[0].clone();
    assert_eq!(line(&ui), "••• ••• · 18s left");
    ui.app.reveal_field("totp");
    ui.press("alt+t");
    let code = ui.copied();
    assert_eq!(line(&ui), format!("{} {} · 18s left", &code[..3], &code[3..]));
    assert_eq!(*ui.cleared.lock().unwrap().last().unwrap(), 18, "not longer than the code is good");
    ui.press("alt+p");
    assert_eq!(*ui.cleared.lock().unwrap().last().unwrap(), 30);
}

#[test]
fn the_generator_makes_what_is_chosen() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("database");
    ui.go("f/password").press("ctrl+g");
    assert_eq!(ui.dialog_title(), "Generator");
    assert_eq!(ui.control("made").value.chars().count(), 20);
    ui.fill("length", "37");
    assert_eq!(ui.control("made").value.chars().count(), 37);
    for invalid in ["24.5", "-24", "twenty", "2e1"] {
        ui.app.apply(Did::Control { key: "length".into(), op: Op::Text(invalid.into()) });
        assert_eq!(ui.control("length").value, "37");
    }
    ui.fill("length", "129").press("ctrl+s");
    assert!(ui.control("made").value.is_empty());
    assert_eq!(ui.control("length").error.as_deref(), Some("Enter a whole number from 8 to 128."));
    ui.fill("length", "");
    assert!(ui.control("made").value.is_empty());
    ui.app.apply(Did::Control { key: "length".into(), op: Op::Set("24".into()) });
    assert_eq!(ui.control("made").value.chars().count(), 24);
    ui.go("sort").press("right");
    ui.fill("separator", ".").go("words").press("right");
    let made = ui.control("made").value;
    assert_eq!(made.split('.').count(), 6, "{made}");
    ui.press("ctrl+s");
    assert_eq!(ui.dialog_title(), "New database");
    assert!(ui.control("f/password").value.is_empty(), "still concealed");
    ui.go("f/password").press("ctrl+o");
    assert_eq!(ui.control("f/password").value, made);
    // The next one starts as this one was left, and nothing is lost by leaving.
    ui.press("ctrl+g").go("sort").press("right");
    assert_eq!(ui.control("separator").value, ".");
    ui.go("sort").press("right");
    assert!(ui.control("made").value.len() == 6 && ui.control("made").value.bytes().all(|b| b.is_ascii_digit()));
    ui.press("esc");
    assert_eq!(ui.control("f/password").value, made);

    ui.press("esc enter esc esc ctrl+n").pick("login");
    ui.go("gen/f/recovery-codes").press("enter");
    assert_eq!(ui.dialog_title(), "Recovery codes");
    ui.go("codes").press("left left").press("ctrl+s");
    ui.fill("f/username", "me").press("ctrl+s");
    let login = ui.app.item().unwrap();
    let Some(passcloud_core::FieldValue::Stored { value }) = login.value("recovery-codes") else { panic!("no codes") };
    assert_eq!(value.reveal().as_array().unwrap().len(), 8);
    let original = value.reveal().clone();
    let item = login.id.clone();
    let field = "recovery-codes";
    let check = |ui: &mut Ui, done| {
        ui.app.apply(Did::Field { id: field.into(), op: crate::did::FieldOp::Check { at: 0, done } });
    };
    check(&mut ui, true);
    assert_eq!(crate::present::stored(ui.app.item().unwrap(), field), Some(&original));
    ui.app.reveal_field(field);
    check(&mut ui, true);
    ui.app.copy_field(field);
    assert_eq!(ui.copied().lines().count(), 7);
    let mut reopened = self::ui(tmp.path());
    reopened.app.show_record(&item);
    reopened.app.reveal_field(field);
    assert!(reopened.app.fields().iter().find(|f| f.id == field).unwrap().checks[0]);
    check(&mut reopened, false);
    reopened.app.copy_field(field);
    assert_eq!(reopened.copied().lines().count(), 8);
}

#[test]
fn the_dashboard_lists_findings_that_can_be_opened_and_dismissed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.keep("Old forum", "me", "letmein");
    ui.keep("New forum", "me2", "letmein");
    ui.command("security dashboard");
    let score = |ui: &Ui| -> u32 { ui.dialog_title().split_whitespace().nth(2).unwrap().parse().unwrap() };
    let before = score(&ui);
    let groups: Vec<String> = ui.lines().into_iter().map(|line| line.2).collect();
    assert!(groups.contains(&"Weak passwords (2)".to_owned()), "{groups:?}");
    assert!(groups.contains(&"Reused passwords (2)".to_owned()), "{groups:?}");
    assert!(!ui.shows("letmein"), "no finding repeats the secret");

    ui.point_group("Weak passwords").press("ctrl+d");
    assert!(ui.lines().iter().any(|line| line.2 == "Dismissed (1)"));
    assert!(ui.lines().iter().any(|line| line.2 == "Weak passwords (1)"));
    // The approval is in the vault, for every device.
    let mut other = ui_of(tmp.path());
    assert_eq!(other.app.session.as_ref().unwrap().policy().exceptions.len(), 1);
    other.command("security dashboard");
    other.point_group("Dismissed").press("ctrl+d");
    assert!(!other.lines().iter().any(|line| line.2.starts_with("Dismissed")));
    ui.app.tick(NOW + 500, 2027);
    assert!(ui.app.session.as_ref().unwrap().policy().exceptions.is_empty());

    // The policy changes what counts.
    ui.press("esc").command("security policy");
    ui.fill("minPasswordBits", "0").press("ctrl+s");
    assert!(ui.app.dialog.is_none());
    ui.command("security dashboard");
    assert!(!ui.lines().iter().any(|line| line.2.starts_with("Weak")));
    assert!(score(&ui) > before);

    ui.point_group("Reused passwords");
    let title = ui.lines()[ui.json()["vault"]["dialog"]["pick"].as_u64().unwrap() as usize].0.clone();
    ui.press("enter");
    assert!(ui.app.dialog.is_none());
    assert_eq!(ui.app.item().unwrap().title, title);
}

/// A second window on the same vault.
fn ui_of(dir: &Path) -> Ui {
    ui(dir)
}

#[test]
fn a_file_from_another_program_is_shown_before_it_is_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.file_panels = true;
    ui.app.act(Action::Import);
    assert_eq!(ui.app.wants_file.take(), Some(Action::Import));
    let csv = "Account,Secret,Team\nmail,hunter2-hunter2,work\nbank,correct-horse,home\n";
    ui.app.use_bytes(Action::Import, "accounts.csv", csv.as_bytes().to_vec());
    assert_eq!(ui.control("format").value, "Other CSV");
    ui.set("column/0", "title").set("column/1", "Password").set("column/2", "folder");
    assert!(ui.controls().iter().any(|c| c.label == "2 records: 2 Login, in 2 folders."));
    assert!(!ui.shows("hunter2") && ui.app.session.as_ref().unwrap().items().is_empty());
    ui.press("ctrl+s");
    assert_eq!(ui.status(), "Imported 2 records.");
    assert_eq!(ui.value("mail", "password"), json!("hunter2-hunter2"));
    let session = ui.app.session.as_ref().unwrap();
    let mail = ui.find("mail");
    assert_eq!(session.folder_path(mail.folder.as_ref().unwrap())[0].title, "work");

    // A backup of this profile is merged, not previewed.
    ui.app.act(Action::Export);
    assert_eq!(ui.app.wants_file.take(), Some(Action::Export));
    let backup = tmp.path().join("all.passcloud");
    ui.app.use_file(Action::Export, &backup);
    ui.app.use_file(Action::Import, &backup);
    assert!(ui.app.dialog.is_none() && ui.status().contains("already up to date"), "{}", ui.status());

    ui.app.use_bytes(Action::Import, "what.bin", vec![0, 1, 2]);
    assert_eq!(ui.control("format").value, "");
}

#[test]
fn exports_that_can_be_read_are_warned_about_first() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(&tmp.path().join("vault"));
    ui.app.file_panels = true;
    ui.keep("Wi-Fi", "admin", "kept-wifi-password");
    let schema = r#"{"id":"boat-1","version":1,"name":"Boat","fields":[{"id":"mooring","label":"Mooring","type":"short-text"}]}"#;
    ui.app.use_text(Action::ImportSchema, schema.into());
    ui.app.dialog = None;

    let out = |ui: &mut Ui, choose: &str, plain: bool| -> String {
        ui.command("export as").pick(choose);
        if choose == "keepass" {
            ui.typed("file-password").press("enter").typed("file-password").press("enter");
        }
        if plain {
            assert_eq!(ui.json()["vault"]["dialog"]["title"], "Not encrypted", "{choose}");
            assert_eq!(ui.app.wants_file, None, "nothing before the warning is answered");
            ui.press("enter");
        }
        let action = ui.app.wants_file.take().unwrap_or_else(|| panic!("no file for {choose}"));
        let path = tmp.path().join(choose.replace(' ', "-"));
        ui.app.use_file(action, &path);
        ui.app.dialog = None;
        String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned()
    };
    assert!(out(&mut ui, "everything as json", true).contains("kept-wifi-password"));
    assert!(out(&mut ui, "passwords as csv", true).contains("kept-wifi-password"));
    assert!(out(&mut ui, "ssh config", true).len() < 100);
    out(&mut ui, "one-time", true);
    let words = ui.app.session.as_ref().unwrap().fingerprint();
    assert!(out(&mut ui, "emergency kit", true).contains(&words));
    assert!(!out(&mut ui, "keepass", false).contains("kept-wifi-password"));
    assert!(!out(&mut ui, "encrypted backup", false).contains("kept-wifi-password"));
    assert!(out(&mut ui, "recovery profile", false).contains("passcloud-profile"));
    let definition = out(&mut ui, "boat", false);
    assert!(definition.contains("Mooring") && !definition.contains("Wi-Fi"));

    ui.press("ctrl+n").pick("environment");
    ui.fill("f/environment", "staging").go("add/f/variables").press("enter");
    ui.fill("f/variables/0/name", "TOKEN").fill("f/variables/0/value", "abc").press("ctrl+s");
    assert!(ui.app.dialog.is_none(), "{}", ui.json()["vault"]["dialog"]);
    let env = out(&mut ui, "as .env", true);
    assert!(env.contains("TOKEN") && env.contains("abc"), "{env}");
}

#[test]
fn vaults_are_made_switched_searched_together_and_locked_together() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("data/vaults/work");
    VaultStore::folder(&work).create(&mut Session::create_with(keys(), &setup()).unwrap()).unwrap();
    let mut ui = device_ui(tmp.path());
    assert_eq!(ui.app.vault_names(), ["default", "work"]);
    ui.keep("github", "home", "home-password-1");

    ui.command("vaults").pick("work");
    assert!(ui.app.session.is_none());
    assert_eq!(ui.json()["lock"]["vault"], "work");
    ui.app.unlock(keys());
    ui.app.dialog = None;
    ui.keep("gitlab", "office", "office-password-1");

    assert_eq!(ui.search("git"), ["github", "gitlab"]);
    let sides: Vec<Value> =
        ui.json()["vault"]["rows"].as_array().unwrap().iter().map(|row| row["side"].clone()).collect();
    assert_eq!(sides, [json!("default · kept"), json!("work · kept")]);
    ui.press("up enter");
    assert_eq!((ui.app.vault_name(), ui.copied()), ("default", "home-password-1".into()));
    assert_eq!(ui.search("vault:work git"), ["gitlab"]);
    assert_eq!(ui.search(""), ["gitlab"], "with nothing asked for, only the vault on screen");

    // One lock closes them all.
    ui.press("ctrl+l");
    assert!(ui.app.session.is_none());
    ui.press("ctrl+o");
    assert!(ui.app.session.is_none() && ui.app.vault_name() == "default", "{}", ui.app.vault_name());

    ui.app.unlock(keys());
    ui.app.dialog = None;
    ui.command("vaults").pick("new vault");
    ui.fill("name", "a/b").press("ctrl+s");
    assert!(ui.json()["vault"]["dialog"]["problem"].as_str().unwrap().contains("letters"));
    ui.fill("name", "Side").press("ctrl+s");
    assert!(ui.app.session.is_none() && ui.app.flow() == Flow::New);
    assert_eq!(ui.app.vault_names(), ["default", "work", "Side"]);
    // The unlocked one is still open behind the new one, until the idle lock.
    ui.press("ctrl+o");
    assert!(ui.app.session.is_some() && ui.app.vault_name() == "default");
    // Default never locks on its own; the parked work vault's shorter timeout still locks both.
    for (name, minutes) in [("default", 0), ("work", 5)] {
        ui.app.activate(name);
        if name == "work" {
            ui.app.unlock(keys());
        }
        let session = ui.app.session.as_mut().unwrap();
        ui.app.dir.save_settings(session, |s| s.auto_lock_minutes = minutes, NOW).unwrap();
    }
    ui.app.activate("default");
    ui.app.tick(NOW + 299_999, 2027);
    assert!(ui.app.session.is_some());
    ui.app.tick(NOW + 300_000, 2027);
    assert!(ui.app.session.is_none());
    ui.press("ctrl+o");
    assert!(ui.app.session.is_none(), "every vault was locked");
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend([7; 64]);
    bytes
}

/// The control of the open sheet that shows the file in a slot.
fn file_value(ui: &Ui, key: &str) -> String {
    ui.control(key).value
}

#[test]
fn files_are_attached_shown_saved_replaced_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.file_panels = true;
    ui.press("ctrl+n").pick("secure note");
    ui.fill("title", "Scans");
    ui.go("attach/f/attachments").press("enter");
    assert_eq!(ui.app.wants_file.take(), Some(Action::Attach));
    ui.app.use_bytes(Action::Attach, "C:\\scans\\photo.png", png());
    assert_eq!(file_value(&ui, "f/attachments/0"), "photo.png · image/png · 72 B");
    ui.press("ctrl+s");
    assert!(ui.app.dialog.is_none(), "{}", ui.status());

    // The record shows it, with a picture, and no way to copy it as text.
    let field = &ui.json()["vault"]["item"]["fields"][0];
    assert_eq!((field["copy"].as_bool(), field["files"][0]["image"].as_bool()), (Some(false), Some(true)));
    let id = field["files"][0]["id"].as_str().unwrap().to_owned();
    assert!(ui.app.preview(&id).unwrap().starts_with("data:image/png;base64,iVBORw0KGgo"));
    assert!(ui.app.preview("aaaaaaaaaaaaaaaaaaaaaaaaaa").is_none());

    // A copy comes out as it went in.
    ui.app.apply(Did::SaveFile { field: "attachments".into(), file: id.clone() });
    assert_eq!(ui.app.wants_file.take(), Some(Action::ExportAs));
    assert_eq!(ui.app.export_name(), "photo.png");
    assert_eq!(*ui.app.export_file().unwrap(), png());

    // Another content is the next revision of the same attachment.
    let series = |ui: &Ui| ui.value("Scans", "attachments")[0]["series"].clone();
    let before = series(&ui);
    ui.press("ctrl+e").go("f/attachments/0").press("ctrl+e");
    assert_eq!(ui.app.wants_file.take(), Some(Action::Attach));
    ui.app.use_bytes(Action::Attach, "notes.txt", b"hello".to_vec());
    assert_eq!(file_value(&ui, "f/attachments/0"), "notes.txt · text/plain · 5 B");
    ui.press("ctrl+s");
    assert_eq!(series(&ui), before);

    // Too large is said at once, and adds nothing.
    ui.press("ctrl+e").go("attach/f/attachments").press("enter");
    ui.app.use_bytes(Action::Attach, "big.bin", vec![0; (32 << 20) + 1]);
    assert!(ui.status().contains("32 MB"), "{}", ui.status());
    assert!(!ui.controls().iter().any(|c| c.key == "f/attachments/1"));

    ui.go("f/attachments/0").press("ctrl+d ctrl+s");
    assert!(ui.value("Scans", "attachments").is_null());
}

#[test]
fn a_missing_file_is_said_and_abandoned_content_is_swept() {
    let tmp = tempfile::tempdir().unwrap();
    let chunks = || std::fs::read_dir(tmp.path().join("attachments")).map_or(0, Iterator::count);
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("secure note");
    ui.fill("title", "Scans");
    // Without file panels, a path is typed.
    let source = tmp.path().join("source.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();
    ui.go("attach/f/attachments").press("enter").typed(source.to_str().unwrap()).press("enter");
    assert_eq!(file_value(&ui, "f/attachments/0"), "source.pdf · application/pdf · 8 B");
    ui.press("ctrl+s");
    // A second one is attached and then abandoned.
    ui.press("ctrl+e").go("attach/f/attachments").press("enter").typed(source.to_str().unwrap()).press("enter");
    ui.press("esc enter");
    assert_eq!(chunks(), 2);

    let later = |ui: &mut Ui| {
        ui.app.lock_now();
        ui.app.tick(NOW + 8 * 86_400_000, 2027);
        ui.app.unlock(keys());
        ui.app.dialog = None;
    };
    later(&mut ui);
    assert_eq!(chunks(), 1, "only what a record holds is left");

    for entry in std::fs::read_dir(tmp.path().join("attachments")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    later(&mut ui);
    ui.search("scans");
    let file = &ui.json()["vault"]["item"]["fields"][0]["files"][0];
    assert_eq!((file["missing"].as_bool(), file["image"].as_bool()), (Some(true), Some(false)));
}

/// A login with a website, saved.
fn site(ui: &mut Ui, title: &str, url: &str) {
    ui.keep(title, "spencer", &format!("{title}-password-long"));
    ui.app.act(Action::Edit);
    ui.go("add/f/websites").press("enter").typed(url).press("ctrl+s");
}

#[test]
fn the_palette_browses_fields_without_copying_until_enter() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    site(&mut ui, "Atlas", "https://atlas.test");
    ui.command("add a field").pick("pin");
    ui.fill("label", "Door").press("ctrl+s").fill("f/door", "4711").press("ctrl+s");
    ui.keep("Other", "elsewhere", "another-password");
    ui.app.open_palette(None);
    let id = ui.find("Atlas").id.to_string();
    ui.app.apply(Did::Row { id });
    assert!(ui.dialog_title().contains("Atlas"));
    assert!(!ui.shows("4711") && !ui.shows("Atlas-password-long"));
    ui.typed("no match").press("enter esc");
    assert!(ui.copied.lock().unwrap().is_empty());
    assert_eq!(ui.app.focus, Focus::Prompt);
    ui.typed("atlas").press("right").pick("door");
    assert_eq!(ui.copied(), "4711");
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));
    ui.app.open_palette(None);
    ui.typed("atlas").press("right").pick("password");
    assert_eq!(ui.copied(), "Atlas-password-long");
    assert!(!ui.app.in_palette());
}

#[test]
fn palette_folders_filter_search_and_back_tracks_the_parent_path() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.keep("Outside", "elsewhere", "outside-password");
    ui.command("new folder").fill("name", "Work/Servers").press("ctrl+s");
    ui.keep("Atlas", "atlas-user", "atlas-password");
    ui.command("folders").pick("all records");
    ui.command("new folder").fill("name", "Home/Servers").press("ctrl+s");
    ui.keep("Home server", "home-user", "home-password");
    ui.search("home");
    ui.app.open_palette(None);
    ui.press("backtab").typed("servers");
    assert_eq!(ui.lines().iter().map(|row| row.0.as_str()).collect::<Vec<_>>(), ["Home/Servers", "Work/Servers"]);
    ui.press("down enter");
    assert_eq!(ui.titles(), ["Atlas"]);
    assert_eq!(ui.app.focus, Focus::Prompt);
    ui.typed("at").press("right esc");
    assert_eq!(ui.app.prompt.text(), "at");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Work/Servers");
    ui.press("esc");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Work");
    assert_eq!(ui.titles(), ["Atlas"]);
    ui.app.apply(Did::Act { action: Action::Back });
    assert_eq!(ui.app.scope, Scope::All);
    assert!(ui.titles().contains(&"Outside".into()));
    ui.app.apply(Did::Act { action: Action::Folders });
    ui.pick("work/servers").press("right").pick("username");
    assert_eq!(ui.copied(), "atlas-user");
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));
    assert_eq!(ui.app.prompt.text(), "home");
    assert_eq!(ui.json()["vault"]["scope"]["label"], "Folder: Home/Servers");
}

#[test]
fn the_palette_finds_runs_and_puts_back_what_the_window_showed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    site(&mut ui, "Slack", "https://slack.com");
    site(&mut ui, "Atlas", "https://atlas.test");
    ui.search("atlas");
    ui.press("enter");
    ui.search("atl");

    // What is in front ranks first, over what was used.
    ui.app.open_palette(Some("Slack".into()));
    assert_eq!(ui.titles()[0], "Slack");
    let screen = ui.json();
    assert_eq!((screen["palette"].as_bool(), screen["vault"]["item"].is_null()), (Some(true), true));
    assert_eq!(screen["vault"]["hints"][0]["key"], "enter");
    ui.press("tab");
    assert!(matches!(ui.app.dialog, Some(Dialog::Pick(_))), "tab lists the actions");
    ui.press("esc");
    assert!(ui.app.in_palette() && ui.app.dialog.is_none());
    ui.typed("atlas").press("enter");
    assert_eq!(ui.copied(), "Atlas-password-long");
    assert!(!ui.app.in_palette());
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));
    assert_eq!(ui.app.prompt.text(), "atl", "the window is as it was");

    // Opening the record takes the window.
    ui.app.open_palette(None);
    ui.typed("slack").press("shift+enter");
    assert_eq!((ui.app.take_leave(), ui.app.in_palette(), ui.app.focus), (Some(Leave::Show), false, Focus::Recipe));
    assert_eq!(ui.app.item().unwrap().title, "Slack");

    // A record made in the palette stays in it, ready for enter.
    ui.press("esc esc");
    ui.app.open_palette(None);
    ui.press("ctrl+n");
    ui.fill("title", "Made here").fill("f/password", "quick-made-password").press("ctrl+s");
    assert!(ui.app.in_palette() && ui.app.dialog.is_none(), "{}", ui.status());
    ui.press("enter");
    assert_eq!(ui.copied(), "quick-made-password");
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));

    // While something is being edited in the window, the palette leaves it alone.
    ui.search("slack");
    ui.press("ctrl+e").fill("f/username", "half typed");
    ui.app.open_palette(None);
    assert!(ui.app.dialog.is_none());
    ui.typed("atlas").press("alt+u");
    assert_eq!(ui.copied(), "spencer");
    assert_eq!(ui.control("f/username").value, "half typed");

    // Locked, it asks to unlock, then searches; esc puts it away.
    ui.app.dialog = None;
    ui.app.lock_now();
    assert!(ui.app.palette_can_open());
    ui.app.open_palette(None);
    assert_eq!((ui.json()["palette"].as_bool(), ui.json()["lock"]["title"].as_str()), (Some(true), Some("Unlock")));
    ui.app.unlock(keys());
    assert!(ui.app.in_palette() && ui.app.dialog.is_none());
    ui.press("esc");
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));
    ui.app.lock_now();
    ui.app.open_palette(None);
    ui.press("esc");
    assert_eq!(ui.app.take_leave(), Some(Leave::Hide));
}

/// The page a browser extension has in front.
fn on_page(ui: &mut Ui, address: &str) {
    ui.app.dialog = None;
    ui.app.can_fill = true;
    ui.app.page = Some(address.into());
    ui.app.start_search = Some(passcloud_core::site_name(address, true));
    ui.search(&passcloud_core::site_name(address, true));
}

fn filled(ui: &mut Ui) -> Value {
    let fill = ui.app.wants_fill.take().unwrap_or_else(|| panic!("nothing to fill: {}", ui.status()));
    serde_json::from_str::<Value>(&fill).unwrap()["values"].clone()
}

#[test]
fn websites_are_matched_by_their_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    site(&mut ui, "Shop", "https://example.co.uk/account");

    // The usual rule is the host name, so another host of the domain asks first.
    on_page(&mut ui, "https://pay.example.co.uk/checkout");
    assert!(!ui.titles().contains(&"Shop".to_owned()), "{:?}", ui.titles());
    ui.search("shop");
    ui.app.act(Action::Fill);
    assert!(ui.app.wants_fill.is_none() && ui.shows("This page is pay.example.co.uk."));
    ui.press("esc");

    ui.press("ctrl+e").go("match/websites/0").press("enter").pick("any subdomain").press("ctrl+s");
    assert_eq!(ui.find("Shop").extra["autofillMatch"]["https://example.co.uk/account"], "domain");
    on_page(&mut ui, "https://pay.example.co.uk/checkout");
    assert_eq!(ui.app.item().map(|i| i.title.as_str()), Some("Shop"), "found by its rule, and picked");
    ui.press("enter");
    assert_eq!(filled(&mut ui)["username"], "spencer");

    ui.search("shop");
    ui.press("ctrl+e").go("match/websites/0").press("enter").pick("never").press("ctrl+s");
    on_page(&mut ui, "https://example.co.uk/account");
    ui.search("shop");
    ui.app.act(Action::Fill);
    assert!(ui.app.wants_fill.is_none() && ui.app.dialog.is_none() && ui.status().contains("never"));
}

#[test]
fn cards_and_identities_fill_by_their_roles() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.press("ctrl+n").pick("identity");
    ui.fill("f/given-name", "Ada").fill("f/family-name", "Lovelace");
    ui.go("add/f/addresses")
        .press("enter")
        .fill("f/addresses/0/street", "1 Main St")
        .fill("f/addresses/0/city", "Bend");
    ui.fill("f/addresses/0/postalCode", "97701").press("ctrl+s");
    on_page(&mut ui, "https://shop.test/checkout");
    ui.search("ada");
    ui.app.act(Action::Fill);
    assert!(ui.shows("This page is shop.test."), "a record with no website always asks");
    ui.press("enter");
    let values = filled(&mut ui);
    assert_eq!(values["name"], "Ada Lovelace");
    assert_eq!(
        (values["street-address"].as_str(), values["address-level2"].as_str()),
        (Some("1 Main St"), Some("Bend"))
    );
    assert_eq!(values["postal-code"], "97701");

    ui.app.page = None;
    ui.app.start_search = None;
    ui.search("");
    ui.press("ctrl+n").pick("credit card");
    ui.fill("title", "Visa").fill("f/cardholder", "Ada Lovelace").fill("f/number", "4111111111111111");
    ui.fill("f/expiration", "2029-04").press("ctrl+s");
    on_page(&mut ui, "https://shop.test/checkout");
    ui.search("visa");
    ui.app.act(Action::Fill);
    ui.press("enter");
    let values = filled(&mut ui);
    assert_eq!(values["cc-number"], "4111111111111111");
    assert_eq!((values["cc-exp"].as_str(), values["cc-exp-year"].as_str()), (Some("04/29"), Some("2029")));

    // The security code asks for the master password before it goes anywhere.
    ui.app.dialog = None;
    ui.press("ctrl+e").fill("f/verification-code", "737").press("ctrl+s");
    ui.app.act(Action::Fill);
    ui.press("enter");
    assert!(ui.app.wants_fill.is_none() && ui.shows("Unlock again"));
}

#[test]
fn shortcuts_are_changed_to_sequences_and_kept_on_the_device() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = device_ui(tmp.path());
    ui.keep("GitHub", "spencer", "correct-kept-password");
    ui.command("keyboard").pick("copy username");
    ui.press("ctrl+u").typed("ctrl+k u").press("enter");
    ui.press("esc");
    assert!(ui.app.dialog.is_none(), "{}", ui.json()["vault"]["dialog"]);

    ui.search("github");
    let before = ui.copied.lock().unwrap().len();
    ui.press("alt+u");
    assert_eq!(ui.copied.lock().unwrap().len(), before);
    ui.press("ctrl+k");
    assert_eq!(ui.json()["vault"]["pending"], true);
    ui.press("u");
    assert_eq!(ui.copied(), "spencer");
    assert_eq!(ui.json()["vault"]["shortcuts"], json!(["ctrl+k"]));
    assert_eq!(ui.app.prompt.text(), "github", "the second key is not typed");

    let mut again = device_ui(tmp.path());
    again.search("github");
    again.press("ctrl+k u");
    assert_eq!(again.copied(), "spencer");
}

#[test]
fn system_only_lock_waits_for_a_system_event_and_has_a_timed_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let mut mac = ui(tmp.path());
    mac.app.system_lock_available = true;
    assert!(!mac.app.lock_on_system_event(), "the timed default is unchanged");
    mac.command("settings").press("down down down enter").pick("system events only").press("esc");
    mac.app.tick(NOW + 24 * 60 * 60 * 1000, 2027);
    assert!(mac.app.session.is_some());
    assert!(mac.app.lock_on_system_event());
    assert!(mac.app.session.is_none() && mac.shows("Locked by a system event."));
    assert!(!mac.app.lock_on_system_event());

    let mut other = ui(tmp.path());
    other.command("settings").press("down down enter");
    assert!(!other.shows("System events only"), "the host cannot offer system events");
    other.press("esc esc");
    assert!(!other.app.lock_on_system_event());
    other.app.tick(NOW + 899_999, 2027);
    assert!(other.app.session.is_some());
    other.app.tick(NOW + 900_000, 2027);
    assert!(other.app.session.is_none());
}

#[test]
fn the_timer_and_device_lock_can_both_be_on_and_mac_activity_delays_only_the_timer() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.system_lock_available = true;
    ui.command("settings").press("down down enter down enter").pick("1 minute").press("esc");
    let session = ui.app.session.as_ref().unwrap();
    assert_eq!(session.auto_lock_minutes(), 1);
    assert!(session.locks_on_system_event());

    ui.app.tick_with_device_idle(NOW + 120_000, 2027, Some(3_000));
    assert!(ui.app.session.is_some(), "activity in another Mac app counts");
    assert!(ui.app.lock_on_system_event(), "the system lock does not wait for the timer");
    ui.app.unlock(keys());
    ui.app.tick_with_device_idle(NOW + 180_000, 2027, Some(60_000));
    assert!(ui.app.session.is_none(), "both triggers still apply");
}

#[test]
fn github_device_confirmation_copies_the_code_and_only_opens_github() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.app.dialog = Some(Dialog::github_device("ABCD-EFGH".into()));
    assert!(ui.app.wants_open.is_none());
    ui.press("enter");
    assert_eq!(ui.copied(), "ABCD-EFGH");
    assert_eq!(ui.app.wants_open.as_deref(), Some("https://github.com/login/device"));
    ui.press("esc");
    assert!(ui.app.dialog.is_none());
}

#[test]
fn quick_access_is_set_from_the_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = device_ui(tmp.path());
    (ui.app.file_panels, ui.app.palette_available) = (true, true);
    ui.app.act(Action::Settings);
    let rows = ui.json()["vault"]["dialog"]["rows"].clone();
    let at = rows.as_array().unwrap().iter().position(|r| r["label"] == "Quick access from any app").unwrap();
    ui.app.apply(Did::Point { at });
    ui.press("enter ctrl+u").typed("k").press("enter");
    assert!(ui.shows("Hold ctrl, alt or cmd as well."));
    ui.press("ctrl+u").typed("cmd+shift+k").press("enter");
    assert!(ui.app.wants_shortcut && ui.app.shortcut == "Cmd+Shift+K");
    assert_eq!(ui.json()["vault"]["dialog"]["kind"], "settings");
    assert_eq!(device_ui(tmp.path()).app.shortcut, "Cmd+Shift+K");
}

#[test]
fn the_sync_list_merges_the_folder_and_says_what_it_did() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(&tmp.path().join("vault"));
    ui.command("sync");
    assert!(ui.shows("The vault is in"), "{}", ui.json()["vault"]["dialog"]);
    assert!(ui.shows("Connect a git repository…"));
    ui.pick("merge what");
    assert!(ui.app.is_deriving() && ui.json()["vault"]["deriving"] == true);
    ui.app.derive();
    assert_eq!(ui.json()["vault"]["dialog"]["title"], "Synced");
    assert!(ui.shows("Nothing new for this device."));
}

#[test]
fn a_custom_field_is_filled_into_the_form_field_it_names() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    site(&mut ui, "Bank", "https://bank.test");
    ui.press("ctrl+e").go("custom/add").press("enter").pick("short text");
    ui.fill("label", "Customer number");
    ui.go("autofill").press("enter").pick("a field by its name");
    ui.fill("autofill/name", "customerNo").press("ctrl+s");
    ui.fill("f/customer-number", "99-1234").press("ctrl+s");
    on_page(&mut ui, "https://bank.test/login");
    ui.press("enter");
    assert_eq!(filled(&mut ui)["custom:customerNo"], "99-1234");
}

// ── Layouts, closer looks and sharing ──────────────────────────────────────────────────

impl Ui {
    /// Saves a search as a view with a layout, and opens it.
    fn view(&mut self, query: &str, layout: &str) -> &mut Self {
        self.press("esc esc").typed(query).command("save search as a view");
        self.fill("name", layout);
        self.go("layout");
        for _ in 0..LAYOUTS.iter().position(|(id, _)| *id == layout).unwrap() {
            self.press("right");
        }
        assert_eq!(self.control("layout").value, layout);
        self.press("ctrl+s");
        assert!(self.app.dialog.is_none(), "{}", self.json()["vault"]["dialog"]);
        self
    }

    fn put(&mut self, item: Item) -> Id {
        let id = item.id.clone();
        assert!(self.app.store(item));
        self.app.search_changed();
        id
    }

    fn rows(&self) -> Vec<Value> {
        self.json()["vault"]["rows"].as_array().unwrap().clone()
    }

    /// One member of every row.
    fn column(&self, key: &str) -> Vec<String> {
        self.rows().iter().map(|row| row[key].as_str().unwrap_or_default().to_owned()).collect()
    }

    fn layout(&self) -> Value {
        self.json()["vault"]["layout"].clone()
    }
}

/// A record of a user's own with one field of a type.
fn with_field(title: &str, kind: &str, display: Option<Display>, value: impl Into<Value>) -> Item {
    let mut item = Item::record("custom", title);
    let mut def = FieldDef::new("it", "It", kind);
    def.display = display;
    item.custom.push(def);
    item.set_value("it", Some(FieldValue::stored(value)));
    item
}

#[test]
fn a_board_moves_cards_by_changing_their_field() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("server", &[("f/hostname", "a.example.com")]);
    ui.make("server", &[("f/hostname", "b.example.com")]);
    ui.make("secure note", &[("f/title", "no environment here")]);
    ui.view("", "kanban");
    let layout = ui.layout();
    assert_eq!(layout["lanes"], json!(["Development", "Staging", "Production", "No environment"]));
    assert_eq!(layout["note"], "1 record without the Environment field not shown.");
    assert_eq!(ui.column("group"), ["No environment", "No environment"]);

    // From the last column, left goes back one, by the keys of the list.
    assert_eq!(ui.app.focus, Focus::List);
    ui.press("left");
    assert_eq!(ui.value("a.example.com", "environment"), json!("Production"));
    assert_eq!(ui.status(), "Moved a.example.com to Production.");
    assert_eq!(ui.column("title"), ["a.example.com", "b.example.com"]);

    let id = ui.find("b.example.com").id.to_string();
    ui.app.apply(Did::Card { id: id.clone(), lane: "Development".into() });
    assert_eq!(ui.column("title"), ["b.example.com", "a.example.com"]);
    ui.command("move card to the next column");
    assert_eq!(ui.value("b.example.com", "environment"), json!("Staging"));
    ui.app.apply(Did::Card { id: id.clone(), lane: "Anywhere".into() });
    assert_eq!(ui.value("b.example.com", "environment"), json!("Staging"), "only a choice");
    ui.app.apply(Did::Card { id, lane: "No environment".into() });
    assert!(ui.value("b.example.com", "environment").is_null());
}

#[test]
fn a_calendar_lists_each_date_and_the_keys_visit_each_record_once() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let mut key = Item::record("api-credential", "Deploy key");
    key.set_value("expiration", Some(FieldValue::stored("2027-03-09")));
    key.custom.push(FieldDef::new("renew", "Renewal", "renewal-date"));
    key.set_value("renew", Some(FieldValue::stored("2027-01-20")));
    ui.put(key);
    let mut old = Item::record("password", "Old");
    old.set_value("password", Some(FieldValue::stored("hunter2")));
    old.set_value("rotation-date", Some(FieldValue::stored("2026-12-01")));
    ui.put(old);
    ui.make("server", &[("f/hostname", "undated.example.com")]);
    ui.view("", "calendar");
    assert_eq!(ui.column("title"), ["Old", "Deploy key", "Deploy key"]);
    assert_eq!(ui.column("day"), ["2026-12-01", "2027-01-20", "2027-03-09"]);
    assert_eq!(ui.column("group"), ["December 2026", "January 2027", "March 2027"]);
    assert_eq!(ui.column("tone"), ["bad", "warn", ""]);
    assert_eq!(ui.column("side")[2], "9 · Expiration");
    assert_eq!(ui.layout()["note"], "1 record with no expiry, renewal or rotation date not shown.");
    assert!(!ui.shows("hunter2"));
    ui.press("down");
    assert_eq!(ui.json()["vault"]["item"]["title"], "Deploy key");
    ui.press("down");
    assert_eq!(ui.json()["vault"]["item"]["title"], "Old", "round again, past the second date of one record");
}

#[test]
fn a_tree_and_a_timeline_and_smart_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let mut work = Item::of_kind(ItemKind::Folder, "Work");
    work.title = "Work".into();
    let work = ui.put(work);
    let mut inner = Item::of_kind(ItemKind::Folder, "Servers");
    inner.folder = Some(work.clone());
    let inner = ui.put(inner);
    ui.put(Item::of_kind(ItemKind::Folder, "Empty"));
    let mut deep = Item::record("server", "deep");
    deep.folder = Some(inner);
    ui.put(deep.clone());
    ui.put(Item::record("server", "loose"));
    ui.view("", "tree");
    assert_eq!(ui.column("group"), ["Work/Servers", "No folder"]);
    assert_eq!(ui.rows()[0]["depth"], 2);
    let folders = ui.layout()["folders"].clone();
    let names: Vec<(&str, u64)> = folders
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap(), f["depth"].as_u64().unwrap()))
        .collect();
    assert_eq!(names, [("Empty", 0), ("Work", 0), ("Servers", 1)]);

    let mut changed = ui.find("deep");
    changed.set_value("os", Some(FieldValue::stored("Debian")));
    // A day later, still at work, so that the vault does not lock.
    ui.app.last_key_ms = NOW + 90_000_000;
    ui.app.tick(NOW + 90_000_000, 2027);
    ui.put(changed);
    ui.view("", "timeline");
    let what: Vec<(String, String)> = ui.column("title").into_iter().zip(ui.column("side")).collect();
    let what: Vec<(&str, &str)> = what.iter().map(|(t, s)| (t.as_str(), s.split_once(" · ").unwrap().1)).collect();
    assert_eq!(what, [("deep", "changed operating system"), ("deep", "created"), ("loose", "created")]);
    assert!(ui.column("day")[0] > ui.column("day")[1]);

    // Saved views are the smart folders, listed with the folders.
    ui.press("esc esc").command("folders");
    assert!(ui.shows("Smart folders"));
    ui.pick("timeline");
    assert_eq!(ui.layout()["kind"], "timeline");
}

#[test]
fn a_graph_shows_links_and_a_map_only_coordinates() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    ui.make("ssh key", &[("f/comment", "deploy")]);
    ui.press("ctrl+n").pick("server").fill("f/hostname", "web.example.com");
    ui.go("f/ssh-keys").press("enter").pick("deploy").press("esc ctrl+s");
    ui.make("server", &[("f/hostname", "alone.example.com")]);
    let cabin = with_field("Cabin", "coordinates", None, json!({"latitude": "45.5", "longitude": "-122.6"}));
    ui.put(cabin);
    ui.view("", "graph");
    assert_eq!(ui.column("title"), ["deploy", "web.example.com"]);
    let rows = ui.rows();
    assert_eq!(rows[0]["group"], "deploy and 1 linked");
    assert_eq!(rows[0]["lines"][0]["text"], "└◀─ web.example.com · SSH keys");
    assert_eq!(rows[1]["lines"][0]["text"], "└─▶ SSH keys: deploy");
    assert_eq!(rows[1]["lines"][0]["id"], rows[0]["id"]);
    assert_eq!(ui.layout()["note"], "2 records with no links not shown.");

    ui.view("", "map");
    assert_eq!(ui.column("title"), ["Cabin"]);
    assert_eq!(ui.column("side"), ["45.5, -122.6"]);
    assert_eq!(ui.rows()[0]["lines"][0]["text"], "It: 45.5, -122.6");
    assert!(ui.layout()["note"].as_str().unwrap().starts_with("Coordinates only: no map is drawn"));
}

#[test]
fn a_gallery_shows_pictures_but_nothing_concealed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let png = b"\x89PNG\r\n\x1a\nnot really";
    let file = {
        let session = ui.app.session.as_mut().unwrap();
        let mut content = &png[..];
        ui.app.dir.add_attachment_from(session, &mut content, png.len() as u64, "cat.png", "image/png", NOW).unwrap()
    };
    let mut pet = with_field("Pet", "image", None, file.value());
    pet.custom.push(FieldDef::new("chip", "Chip", "short-text"));
    pet.set_value("chip", Some(FieldValue::stored("985-112")));
    pet.custom.push(FieldDef::new("code", "Code", "password"));
    pet.set_value("code", Some(FieldValue::stored("hunter2")));
    pet.tags = vec!["home".into()];
    ui.put(pet);
    ui.view("", "gallery");
    let row = ui.rows()[0].clone();
    assert_eq!(row["image"], file.id.to_string());
    assert_eq!(row["lines"], json!([{"text": "Chip: 985-112", "id": null}]));
    assert!(!ui.shows("hunter2"));
    assert!(ui.app.preview(&file.id.to_string()).unwrap().starts_with("data:image/png;base64,"));

    ui.command("tag colors").pick("home").pick("green");
    assert_eq!(ui.app.tag_colors()["home"], "green");
    ui.press("esc");
    assert_eq!(ui.rows()[0]["color"], "green");
    assert_eq!(ui.json()["vault"]["item"]["tags"], json!([{"name": "home", "color": "green"}]));
}

#[test]
fn strength_charts_and_changes_are_drawn_without_showing_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let mut item = with_field("Numbers", "integer", Some(Display::Sparkline), 1);
    for (id, kind, display) in [("pw", "password", Display::Strength), ("plan", "long-text", Display::Diff)] {
        let mut def = FieldDef::new(id, id, kind);
        def.display = Some(display);
        item.custom.push(def);
    }
    item.set_value("pw", Some(FieldValue::stored("hunter2")));
    item.set_value("plan", Some(FieldValue::stored("one\ntwo")));
    ui.put(item.clone());
    let mut item = ui.find("Numbers");
    item.set_value("it", Some(FieldValue::stored(9)));
    item.set_value("plan", Some(FieldValue::stored("one\nthree")));
    ui.app.tick(NOW + 1000, 2027);
    ui.put(item);
    let fields = ui.json()["vault"]["item"]["fields"].clone();
    assert_eq!(fields[0]["chart"]["kind"], "sparkline");
    assert_eq!(fields[0]["lines"], json!(["▁█ 1 → 9"]));
    assert_eq!(fields[1]["lines"][0], "••••••••");
    assert_eq!(fields[1]["meter"]["word"], "very weak");
    assert_eq!(fields[2]["lines"], json!(["  one", "- two", "+ three"]));
    assert!(!ui.shows("hunter2"));

    // The versions compare in a list of their own, hidden values still hidden.
    let mut item = ui.find("Numbers");
    item.set_value("pw", Some(FieldValue::stored("correct horse")));
    ui.app.tick(NOW + 2000, 2027);
    ui.put(item);
    ui.command("earlier versions").press("d");
    assert!(ui.shows("Changes since") && ui.shows("••••••••") && !ui.shows("hunter2"));
    ui.press("esc r d");
    assert!(ui.shows("- hunter2") && ui.shows("+ correct horse"));
}

#[test]
fn a_value_is_shown_large_or_as_a_code() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(tmp.path());
    let mut wifi = Item::record("wireless-network", "Home");
    wifi.set_value("ssid", Some(FieldValue::stored("Nest;5G")));
    wifi.set_value("password", Some(FieldValue::stored("hunter2")));
    ui.put(wifi);
    ui.command("large type");
    let dialog = ui.json()["vault"]["dialog"].clone();
    assert_eq!(dialog["kind"], "show");
    assert_eq!(dialog["characters"][0], json!({"text": "h", "kind": "lower case"}));
    assert_eq!(dialog["characters"].as_array().unwrap().len(), 7);
    ui.press("esc").command("qr code");
    assert_eq!(ui.json()["vault"]["dialog"]["code"]["kind"], "qr");
    let (name, value) = ui.app.looked_at(Look::Qr, Some("password")).unwrap();
    assert_eq!((name.as_str(), value.as_str()), ("Join Nest;5G", "WIFI:T:WPA;S:Nest\\;5G;P:hunter2;;"));

    // A restricted value asks for the master password first, as showing it does.
    ui.press("esc").put(with_field("Seed", "mnemonic-recovery-phrase", None, "abandon ability"));
    ui.search("Seed");
    ui.command("large type");
    assert!(ui.shows("Unlock again") && !ui.shows("abandon"));
}

#[test]
fn chosen_fields_are_shared_and_taken_into_another_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ui = ui(&tmp.path().join("one"));
    ui.keep("Router", "admin-login", "hunter2-hunter2");
    ui.command("share fields");
    assert!(ui.shows("Share fields"));
    ui.press("ctrl+s");
    assert!(ui.shows("Choose at least one field"));
    ui.go("field/0/password").press("enter").go("expires").press("right ctrl+s");
    // The path to write to, over the passphrase that is shown once.
    let file = tmp.path().join("router.passcloud-share");
    ui.press("ctrl+u").typed(file.to_str().unwrap()).press("enter");
    let question = ui.json()["vault"]["dialog"]["question"].as_str().unwrap().to_owned();
    let passphrase = question.lines().next().unwrap().to_owned();
    assert_eq!(passphrase.split('-').count(), 6);
    ui.press("enter");
    assert_eq!(ui.copied(), passphrase);
    ui.press("esc");
    assert!(ui.app.dialog.is_none() && !ui.shows(&passphrase));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("hunter2") && !text.contains("Router"));

    let mut other = self::ui(&tmp.path().join("two"));
    other.app.use_bytes(Action::Import, "router.passcloud-share", text.clone().into_bytes());
    other.typed("wrong passphrase").press("enter");
    assert!(other.shows("Wrong passphrase"));
    other.press("ctrl+u").typed(&passphrase).press("enter");
    assert!(other.shows("Router: Password") && !other.shows("admin-login"));
    other.press("enter");
    let item = other.find("Router");
    assert_eq!(item.fields.len(), 1);
    assert_eq!(other.value("Router", "password"), json!("hunter2-hunter2"));

    // Seven days later it is refused.
    other.app.tick(NOW + 8 * 86_400_000, 2027);
    other.app.unlock(keys());
    other.app.dialog = None;
    other.app.use_bytes(Action::Import, "router.passcloud-share", text.into_bytes());
    other.typed(&passphrase).press("enter");
    assert!(other.shows("That share expired on"));
}
