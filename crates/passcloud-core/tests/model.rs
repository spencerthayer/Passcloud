//! Records, schemas, folders, links, trash and computed fields, through an unlocked session.

use passcloud_core::{
    Condition, FieldDef, FieldValue, Id, Item, ItemKind, Keys, Link, Memory, ProfileFile, Relation, Schema,
    SecurityMode, Session, SiteConfig, VaultStore, builtin, day,
};

const NOW: u64 = 1_800_000_000_000;

fn session() -> Session {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
    Session::create_with(keys, &setup).unwrap()
}

fn put(session: &mut Session, item: Item) -> Id {
    let id = item.id.clone();
    session.put(item, NOW).unwrap();
    id
}

fn with(schema: &str, title: &str, values: &[(&str, FieldValue)]) -> Item {
    let mut item = Item::record(schema, title);
    for (field, value) in values {
        item.set_value(field, Some(value.clone()));
    }
    item
}

fn link(item: &Id, field: Option<&str>) -> FieldValue {
    FieldValue::Reference { to: vec![Link { item: item.clone(), field: field.map(Into::into) }] }
}

#[test]
fn trash_and_removal_are_written_and_reach_every_kind_of_item() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = VaultStore::folder(tmp.path());
    let mut s = session();
    dir.create(&mut s).unwrap();
    let folder = Item::of_kind(ItemKind::Folder, "Work");
    let record = with("server", "web", &[("hostname", FieldValue::stored("web-01"))]);
    let (folder_id, record_id) = (folder.id.clone(), record.id.clone());
    dir.save(&mut s, folder, NOW).unwrap();
    dir.save(&mut s, record, NOW).unwrap();

    let again = |s: &Session| {
        let keys = Keys::from_bytes(s.header().profile.profile_id.clone(), [7; 64], [7; 32]);
        dir.open(keys).unwrap()
    };
    dir.trash(&mut s, &record_id, NOW).unwrap();
    assert!(again(&s).items().is_empty() && again(&s).trashed()[0].id == record_id);
    dir.untrash(&mut s, &record_id, NOW).unwrap();
    assert_eq!(again(&s).items().len(), 1);
    dir.remove(&mut s, &folder_id, NOW).unwrap();
    assert!(again(&s).folders().is_empty());
}

#[test]
fn a_title_takes_the_first_website_and_the_names_of_links() {
    let mut s = session();
    let login = with(
        "login",
        "",
        &[("websites", FieldValue::stored(serde_json::json!(["https://www.a.com/x", "https://b.com"])))],
    );
    assert_eq!(s.title_for(&login), "a.com");
    let database = with("database", "", &[("database", FieldValue::stored("shop"))]);
    assert_eq!(s.title_for(&database), "shop");
    let person = put(&mut s, Item::record("identity", "Ada"));
    let contact = with("emergency-contact", "", &[("identity", link(&person, None))]);
    assert_eq!(s.title_for(&contact), "Ada");
}

#[test]
fn the_master_password_is_checked_again() {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let s = Session::create("correct horse battery staple", None, &setup).unwrap();
    assert!(s.verify("correct horse battery staple", None).is_ok());
    assert!(s.verify("wrong horse battery staple", None).is_err());
}

#[test]
fn every_built_in_schema_makes_a_record_that_saves_and_comes_back() {
    let mut s = session();
    let schemas: Vec<String> = s.schemas().iter().map(|schema| schema.id.clone()).collect();
    assert!(schemas.len() > 100);
    for schema in &schemas {
        put(&mut s, Item::record(schema.clone(), schema.clone()));
    }
    let files = s.files();
    let mut other =
        Session::unlock(s.header().clone(), Keys::from_bytes(s.header().profile.profile_id.clone(), [7; 64], [7; 32]))
            .unwrap();
    for file in files {
        let id = file.path.trim_start_matches("items/").trim_end_matches(".pc").parse().unwrap();
        other.absorb(id, &file.text).unwrap();
    }
    assert_eq!(other.items().len(), schemas.len());
}

#[test]
fn a_custom_schema_is_usable_and_cannot_replace_a_built_in() {
    let mut s = session();
    let mut schema = Schema {
        id: "boat".into(),
        version: 1,
        name: "Boat".into(),
        title: "{name} ({berth})".into(),
        ..Schema::default()
    };
    schema.fields = vec![FieldDef::new("name", "Name", "short-text"), FieldDef::new("berth", "Berth", "short-text")];
    let mut definition = Item::of_kind(ItemKind::Schema, "Boat");
    definition.definition = Some(Box::new(schema.clone()));
    put(&mut s, definition);
    let mut evil = Item::of_kind(ItemKind::Schema, "Login");
    evil.definition =
        Some(Box::new(Schema { id: "login".into(), version: 9, name: "Login".into(), ..Schema::default() }));
    put(&mut s, evil);

    assert_eq!(s.schema("boat"), Some(&schema));
    assert_eq!(s.schema("login"), builtin("login"));
    let boat = with("boat", "", &[("name", FieldValue::stored("Gull"))]);
    assert_eq!(s.title_for(&boat), "Gull");
    // Definitions are not records.
    assert!(s.items().is_empty());
}

#[test]
fn a_value_with_no_definition_is_secret() {
    let s = session();
    let item = with("not-here-yet", "x", &[("something", FieldValue::stored("hunter2"))]);
    let defs = s.defs(&item);
    assert!(defs.len() == 1 && defs[0].is_secret() && !defs[0].searchable());
}

#[test]
fn links_are_followed_and_a_loop_stops() {
    let mut s = session();
    let key = put(&mut s, with("password", "Shared", &[("password", FieldValue::stored("hunter2"))]));
    let server = with("server", "web", &[("password", link(&key, Some("password")))]);
    assert_eq!(s.value_of(&server, "password", 2026, 0).unwrap().unwrap(), "hunter2");
    let server = put(&mut s, server);
    assert_eq!(s.referrers(&key).iter().map(|i| &i.id).collect::<Vec<_>>(), [&server]);

    let mut a = s.get(&key).unwrap().clone();
    a.set_value("password", Some(link(&server, Some("password"))));
    put(&mut s, a.clone());
    assert!(s.value_of(&a, "password", 2026, 0).unwrap().is_err());
}

#[test]
fn a_recipe_still_resolves_through_a_record() {
    let mut s = session();
    let item = Item::derived(s.recipe(SiteConfig::new("x.com", "me")));
    let made = s.value_of(&item, "password", 2026, 0).unwrap().unwrap();
    assert_eq!(made.len(), 16);
    let id = put(&mut s, item);
    assert_eq!(s.value_of(s.get(&id).unwrap(), "password", 2026, 0).unwrap().unwrap(), made);
}

#[test]
fn problems_cover_required_conditions_links_and_uniqueness() {
    let mut s = session();
    let today = day("2026-12-28").unwrap();
    let mut schema = Schema { id: "box".into(), version: 1, name: "Box".into(), ..Schema::default() };
    let mut tag = FieldDef::new("tag", "Tag", "short-text");
    (tag.unique, tag.required) = (true, true);
    let mut owner = FieldDef::new("owner", "Owner", "record-reference");
    owner.relation = Some(Relation { schemas: vec!["login".into()], many: false });
    let mut why = FieldDef::new("why", "Why", "short-text");
    why.required_when = Some(Condition::Filled { field: "owner".into() });
    schema.fields = vec![tag, owner, why];
    let mut definition = Item::of_kind(ItemKind::Schema, "Box");
    definition.definition = Some(Box::new(schema));
    put(&mut s, definition);

    let note = put(&mut s, Item::record("secure-note", "n"));
    put(&mut s, with("box", "one", &[("tag", FieldValue::stored("A"))]));
    let second = with("box", "two", &[("tag", FieldValue::stored("A")), ("owner", link(&note, None))]);
    let messages: Vec<String> = s.problems(&second, today).into_iter().map(|p| p.message).collect();
    let all = messages.join(" ");
    assert!(all.contains("already used") && all.contains("wrong kind") && all.contains("Why"), "{all}");
    assert!(s.problems(&with("box", "three", &[("tag", FieldValue::stored("B"))]), today).is_empty());
}

#[test]
fn a_formula_reads_records_and_never_secrets() {
    let mut s = session();
    let today = day("2026-12-28").unwrap();
    let card = with("password", "p", &[("password", FieldValue::stored("hunter2"))]);
    let card = put(&mut s, card);
    let mut item = with("custom", "c", &[("expires", FieldValue::stored("2027-01-07")), ("other", link(&card, None))]);
    item.custom = vec![
        FieldDef::new("expires", "Expires", "date"),
        FieldDef::new("other", "Other", "record-reference"),
        FieldDef::new("pin", "PIN", "pin"),
    ];
    assert_eq!(s.compute(&item, "days_until({expires})", today).unwrap(), 10);
    assert_eq!(s.compute(&item, "count(other)", today).unwrap(), 1);
    for leak in ["{pin}", "concat(lookup(other.password))", "len({pin})"] {
        assert!(s.compute(&item, leak, today).is_err(), "{leak}");
    }
}

#[test]
fn trash_keeps_and_deleting_does_not() {
    let mut s = session();
    let id = put(&mut s, Item::record("login", "a"));
    s.trash(&id, NOW + 1).unwrap();
    assert!(s.items().is_empty() && s.trashed().len() == 1);
    s.untrash(&id, NOW + 2).unwrap();
    assert!(s.items().len() == 1 && s.trashed().is_empty());
    s.trash(&id, NOW + 3).unwrap();
    s.remove(&id, NOW + 4).unwrap();
    assert!(s.get(&id).is_none() && s.trashed().is_empty());
}

#[test]
fn folders_that_hold_each_other_do_not_loop() {
    let mut s = session();
    let (mut a, mut b) = (Item::of_kind(ItemKind::Folder, "a"), Item::of_kind(ItemKind::Folder, "b"));
    a.folder = Some(b.id.clone());
    b.folder = Some(a.id.clone());
    let a = put(&mut s, a);
    put(&mut s, b);
    let path: Vec<&str> = s.folder_path(&a).iter().map(|f| f.title.as_str()).collect();
    assert_eq!(path, ["b", "a"]);
}

#[test]
fn a_secret_part_guards_the_field_that_holds_it() {
    let mut group = FieldDef::new("keys", "Keys", "field-group");
    group.fields = vec![FieldDef::new("k", "Key", "ssh-private-key")];
    assert!(group.is_secret() && group.highest() >= passcloud_core::Sensitivity::Restricted);
}
