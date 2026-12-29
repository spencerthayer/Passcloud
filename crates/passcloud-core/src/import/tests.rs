use std::io::{Cursor, Write};

use keepass::{Database, DatabaseKey, config::KdfConfig, db::Value as KdbxValue};
use serde_json::{Value, json};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::*;
use crate::{FieldDef, FieldValue, Otp, builtin, validate};

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Imports after checking that the file is recognised as `format`.
fn read(format: Format, bytes: &[u8], filename: &str) -> Imported {
    assert_eq!(detect(bytes, filename), Some(format), "{filename}");
    let out = import(format, bytes, &Options { filename, ..Options::default() }).unwrap();
    sound(&out);
    out
}

/// Every value has a definition and fits it, and no password became anything but stored.
fn sound(out: &Imported) {
    for item in &out.items {
        let mut defs: Vec<FieldDef> = builtin(&item.schema).unwrap().fields.clone();
        for def in &item.custom {
            assert!(!defs.iter().any(|d| d.id == def.id), "{} is defined twice", def.id);
            defs.push(def.clone());
        }
        let mut values = std::collections::HashMap::new();
        for field in &item.fields {
            assert!(defs.iter().any(|d| d.id == field.id), "{}: {} has no definition", item.schema, field.id);
            let FieldValue::Stored { value } = &field.value else { panic!("{} is not stored", field.id) };
            values.insert(field.id.clone(), value.reveal().clone());
        }
        let problems = validate(&defs, &|id| values.get(id).cloned(), crate::day("2027-01-01").unwrap());
        // A source may leave a required field empty; what it did give must fit.
        let wrong: Vec<_> = problems.iter().filter(|p| values.contains_key(&p.field)).collect();
        assert!(wrong.is_empty(), "{}: {wrong:?}", item.title);
    }
}

fn find<'a>(out: &'a Imported, title: &str) -> &'a Item {
    out.items.iter().find(|i| i.title == title).unwrap_or_else(|| panic!("no record {title}"))
}

fn value(item: &Item, field: &str) -> Value {
    match item.value(field) {
        Some(FieldValue::Stored { value }) => value.reveal().clone(),
        _ => Value::Null,
    }
}

/// The value of a field of the record's own, by label, and whether it is hidden.
fn own(item: &Item, label: &str) -> (Value, bool) {
    let def = item.custom.iter().find(|d| d.label == label).unwrap_or_else(|| {
        panic!("{}: no {label} in {:?}", item.title, item.custom.iter().map(|d| &d.label).collect::<Vec<_>>())
    });
    (value(item, &def.id), def.is_secret())
}

fn folder_of(out: &Imported, item: &Item) -> String {
    let mut names = Vec::new();
    let mut next = item.folder.clone();
    while let Some(folder) = next.and_then(|id| out.folders.iter().find(|f| f.id == id)) {
        names.push(folder.title.clone());
        next = folder.folder.clone();
    }
    names.reverse();
    names.join("/")
}

#[test]
fn onepux() {
    let data = json!({"accounts": [{"vaults": [{"attrs": {"name": "Personal"}, "items": [
        {"categoryUuid": "001", "favIndex": 1, "state": "active",
         "overview": {"title": "GitHub", "url": "https://github.com/login", "tags": ["work"]},
         "details": {
            "loginFields": [
                {"designation": "username", "value": "octo", "fieldType": "T"},
                {"designation": "password", "value": "pw-one", "fieldType": "P"}],
            "notesPlain": "hello",
            "passwordHistory": [{"value": "pw-old"}],
            "sections": [{"title": "Extra", "fields": [
                {"id": "TOTP_abc", "title": "one-time password", "value": {"totp": "JBSWY3DPEHPK3PXP"}},
                {"id": "r4nd0m", "title": "Recovery phrase", "value": {"concealed": "apple banana"}},
                {"id": "f1", "title": "key file", "value": {"file": {"documentId": "d1", "fileName": "a.txt"}}}]}]}},
        {"categoryUuid": "002", "overview": {"title": "Visa"}, "details": {"sections": [{"title": "", "fields": [
            {"id": "ccnum", "title": "number", "value": {"creditCardNumber": "4111111111111111"}},
            {"id": "cvv", "title": "verification number", "value": {"concealed": "123"}},
            {"id": "expiry", "title": "expiry date", "value": {"monthYear": 202703}}]}]}}
    ]}]}]})
    .to_string();
    let bytes = zip_of(&[("export.data", data.as_bytes()), ("files/d1__a.txt", b"contents")]);
    let out = read(Format::OnePux, &bytes, "x.1pux");

    let login = find(&out, "GitHub");
    assert_eq!((value(login, "username"), value(login, "password")), (json!("octo"), json!("pw-one")));
    assert_eq!(value(login, "websites"), json!(["https://github.com/login"]));
    assert_eq!(login.site.as_deref(), Some("github.com"));
    assert_eq!(value(login, "totp"), json!("JBSWY3DPEHPK3PXP"));
    assert_eq!(own(login, "Extra: Recovery phrase"), (json!("apple banana"), true));
    assert_eq!(own(login, "Previous passwords"), (json!("pw-old"), true));
    assert_eq!(own(login, "a.txt").0["data"], json!("Y29udGVudHM="));
    assert!(login.favorite && login.tags == ["work"]);
    assert_eq!(folder_of(&out, login), "Personal");

    let card = find(&out, "Visa");
    assert_eq!(card.schema, "credit-card");
    assert_eq!(value(card, "number"), json!("4111111111111111"));
    assert_eq!(value(card, "expiration"), json!("2027-03"));
    assert_eq!(value(card, "verification-code"), json!("123"));
}

#[test]
fn onepassword_item_json() {
    let bytes = br#"{
        "templateUuid": "001",
        "overview": {
            "title": "Test login",
            "url": "https://example.test/login",
            "URLs": [
                {"u": "https://example.test/login", "l": "Primary", "m": "default"},
                {"u": "https://alt.example.test/login", "l": "Alternate"}
            ]
        },
        "details": {
            "fields": [
                {"designation":"password", "type":"P", "value":"fixture-password"},
                {"designation":"username", "type":"T", "value":"me@example.test"}
            ],
            "sections": [{"fields": [
                {"t":"one-time password", "n":"TOTP_test", "k":"concealed",
                 "v":"otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP&period=60"},
                {"t":"Project ID", "n":"random-id", "k":"string", "v":"test-project"},
                {"t":"Username", "n":"random-user", "k":"string", "v":"other-login"},
                {"t":"Backup Codes", "n":"random-codes", "k":"string", "v":"unused-code"},
                {"t":"Notes", "n":"random-secret", "k":"concealed", "v":"private-note"},
                {"t":"Missing file", "n":"random-file", "k":"file", "v":{"documentId":"id","fileName":"file.txt"}}
            ]}],
            "notesPlain": "ordinary note"
        }
    }"#;
    let out = read(Format::OnePasswordJson, bytes, "item.json");
    assert_eq!(out.items.len(), 1);
    let item = find(&out, "Test login");
    assert_eq!(item.schema, "login");
    assert_eq!(value(item, "password"), json!("fixture-password"));
    assert_eq!(value(item, "username"), json!("me@example.test"));
    assert_eq!(value(item, "websites"), json!(["https://example.test/login", "https://alt.example.test/login"]));
    assert_eq!(value(item, "notes"), json!("ordinary note"));
    let totp = value(item, "totp");
    assert_eq!(Otp::parse_uri(totp.as_str().unwrap()).unwrap().factor(), crate::Factor::Totp { period: 60 });
    assert_eq!(own(item, "Project ID"), (json!("test-project"), true));
    assert_eq!(own(item, "Username"), (json!("other-login"), true));
    assert_eq!(own(item, "Backup Codes"), (json!("unused-code"), true));
    assert_eq!(own(item, "Notes"), (json!("private-note"), true));
    assert!(out.warnings.iter().any(|w| w.contains("does not include attachment files")));
}

#[test]
fn onepassword_csv() {
    let csv = "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes,Security Answer\n\
               Mail,https://mail.example.com,me,pw,,true,false,a;b,\"two\nlines\",Rex\n";
    let out = read(Format::OnePasswordCsv, csv.as_bytes(), "1p.csv");
    let item = find(&out, "Mail");
    assert_eq!((value(item, "password"), value(item, "notes")), (json!("pw"), json!("two\nlines")));
    assert_eq!(item.tags, ["a", "b"]);
    assert!(item.favorite && !item.archived);
    assert_eq!(own(item, "Security Answer"), (json!("Rex"), true));
    assert_eq!(out.warnings.len(), 1);
    assert!(!out.warnings[0].contains("Rex"));
}

#[test]
fn lastpass() {
    let csv = "url,username,password,totp,extra,name,grouping,fav\n\
        https://example.com,me,pw,,a note,Site,Work\\Web,1\n\
        http://sn,,,,\"NoteType:Credit Card\nLanguage:en-US\nName on Card:A B\nType:Visa\nNumber:4111111111111111\n\
Security Code:999\nExpiration Date:March,2027\nNotes:line one\nline: two\",Card,,0\n\
        http://sn,,,,\"NoteType:SSH Key\nPrivate Key:-----BEGIN OPENSSH PRIVATE KEY-----\nProc: x\n\
-----END OPENSSH PRIVATE KEY-----\nHostname:box\",Key,,0\n\
        http://sn,,,,just text,Plain,,0\n";
    let out = read(Format::LastPass, csv.as_bytes(), "lastpass.csv");
    let site = find(&out, "Site");
    assert_eq!((value(site, "notes"), folder_of(&out, site)), (json!("a note"), "Work/Web".into()));
    assert!(site.favorite);
    let card = find(&out, "Card");
    assert_eq!(card.schema, "credit-card");
    assert_eq!(value(card, "cardholder"), json!("A B"));
    assert_eq!(value(card, "expiration"), json!("2027-03"));
    assert_eq!(value(card, "verification-code"), json!("999"));
    assert_eq!(value(card, "notes"), json!("line one\nline: two"));
    assert_eq!(own(card, "Type"), (json!("Visa"), true));
    let key = find(&out, "Key");
    assert_eq!(key.schema, "ssh-key");
    assert!(value(key, "private-key").as_str().unwrap().ends_with("Proc: x\n-----END OPENSSH PRIVATE KEY-----"));
    assert_eq!(own(key, "Hostname").0, json!("box"));
    assert_eq!(
        (find(&out, "Plain").schema.as_str(), value(find(&out, "Plain"), "content")),
        ("secure-note", json!("just text"))
    );
}

#[test]
fn codebook_csv() {
    let csv = "Entry,Category,Username,Password,Website,Notes,Account PIN\n\
               Bank,Finance,me,pw,bank.example,n,0042\n";
    let out = read(Format::Codebook, csv.as_bytes(), "codebook.csv");
    let item = find(&out, "Bank");
    assert_eq!(folder_of(&out, item), "Finance");
    assert_eq!(value(item, "websites"), json!(["https://bank.example"]));
    assert_eq!(own(item, "Account PIN"), (json!("0042"), true));
}

#[test]
fn browsers_and_apple() {
    let chrome = "name,url,username,password,note\nx.com,https://x.com/,me,pw,n\n";
    let apple = "Title,URL,Username,Password,Notes,OTPAuth\nX,https://x.com/,me,pw,,otpauth://totp/X:me?secret=JBSWY3DPEHPK3PXP\n";
    let firefox = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\"\n\
                   \"https://www.x.com\",\"me\",\"pw\",,\"https://x.com\",\"{a}\",\"1700000000000\"\n";
    for (format, csv, title) in
        [(Format::Chrome, chrome, "x.com"), (Format::Apple, apple, "X"), (Format::Firefox, firefox, "x.com")]
    {
        let out = read(format, csv.as_bytes(), "passwords.csv");
        let item = find(&out, title);
        assert_eq!((value(item, "username"), value(item, "password")), (json!("me"), json!("pw")), "{format:?}");
        assert_eq!(item.site.as_deref(), Some("x.com"), "{format:?}");
    }
    let out = read(Format::Apple, apple.as_bytes(), "p.csv");
    assert!(value(&out.items[0], "totp").as_str().unwrap().starts_with("otpauth://"));
}

#[test]
fn bitwarden() {
    let file = json!({"encrypted": false, "folders": [{"id": "f", "name": "A/B"}], "items": [
        {"type": 1, "name": "Login", "folderId": "f", "favorite": true, "notes": "n", "newKey": "kept",
         "login": {"username": "me", "password": "pw", "totp": "JBSWY3DPEHPK3PXP",
                   "uris": [{"uri": "https://a.example"}, {"uri": "androidapp://a"}]},
         "fields": [{"name": "PIN", "value": "1234", "type": 1}],
         "passwordHistory": [{"password": "old"}]},
        {"type": 3, "name": "Card", "card": {"cardholderName": "A", "number": "4111111111111111", "brand": "Visa",
         "expMonth": "3", "expYear": "2027", "code": "1"}},
        {"type": 4, "name": "Me", "identity": {"firstName": "A", "lastName": "B", "email": "a@b.example", "ssn": "1-2"}},
        {"type": 2, "name": "Note", "notes": "secret text", "secureNote": {"type": 0}},
        {"type": 5, "name": "Key", "sshKey": {"privateKey": "k", "publicKey": "p", "keyFingerprint": "f"}}
    ]})
    .to_string();
    let out = read(Format::Bitwarden, file.as_bytes(), "bw.json");
    let login = find(&out, "Login");
    assert_eq!(value(login, "websites"), json!(["https://a.example", "androidapp://a"]));
    assert_eq!(folder_of(&out, login), "A/B");
    assert_eq!(own(login, "PIN"), (json!("1234"), true));
    assert_eq!(own(login, "newKey"), (json!("kept"), true));
    assert_eq!(value(find(&out, "Card"), "expiration"), json!("2027-03"));
    assert_eq!(own(find(&out, "Card"), "brand").0, json!("Visa"));
    assert_eq!(value(find(&out, "Me"), "emails"), json!(["a@b.example"]));
    assert_eq!(own(find(&out, "Me"), "ssn"), (json!("1-2"), true));
    assert_eq!(value(find(&out, "Note"), "content"), json!("secret text"));
    assert_eq!(find(&out, "Key").schema, "ssh-key");

    let locked = json!({"encrypted": true, "data": "x"}).to_string();
    let result = import(Format::Bitwarden, locked.as_bytes(), &Options::default());
    assert!(matches!(result, Err(ImportError::Unsupported(_))));
}

/// A database with a group, a protected custom string, an attachment and a binned entry.
fn database() -> Vec<u8> {
    let mut db = Database::new();
    if let KdfConfig::Argon2 { memory, iterations, .. } = &mut db.config.kdf_config {
        (*memory, *iterations) = (1024 * 1024, 2);
    }
    let mut group = db.root_mut().add_group().id();
    db.group_mut(group).unwrap().name = "Web".into();
    {
        let mut parent = db.group_mut(group).unwrap();
        let mut entry = parent.add_entry();
        entry.set_unprotected("Title", "Forum");
        entry.set_unprotected("UserName", "me");
        entry.set_protected("Password", "pw");
        entry.set_protected("Answer", "Rex");
        entry.set_unprotected("otp", "otpauth://totp/F:me?secret=JBSWY3DPEHPK3PXP");
        entry.add_attachment("id_rsa", KdbxValue::protected(b"key".to_vec()));
    }
    group = db.root_mut().add_group().id();
    db.group_mut(group).unwrap().name = "Recycle Bin".into();
    db.meta.recyclebin_uuid = Some(group.uuid());
    db.group_mut(group).unwrap().add_entry().set_unprotected("Title", "Gone");
    let mut bytes = Vec::new();
    db.save(&mut bytes, DatabaseKey::new().with_password("open sesame")).unwrap();
    bytes
}

#[test]
fn kdbx() {
    let bytes = database();
    assert_eq!(detect(&bytes, "db.kdbx"), Some(Format::Kdbx));
    let with = |password| import(Format::Kdbx, &bytes, &Options { password, ..Options::default() });
    assert_eq!(with(None).unwrap_err(), ImportError::NeedsPassword);
    assert_eq!(with(Some("wrong")).unwrap_err(), ImportError::WrongPassword);
    let out = with(Some("open sesame")).unwrap();
    sound(&out);
    let forum = find(&out, "Forum");
    assert_eq!((value(forum, "password"), folder_of(&out, forum)), (json!("pw"), "Web".into()));
    assert!(value(forum, "totp").as_str().unwrap().contains("secret="));
    assert_eq!(own(forum, "Answer"), (json!("Rex"), true));
    assert_eq!(own(forum, "id_rsa").0["data"], json!("a2V5"));
    assert!(find(&out, "Gone").archived && !forum.archived);
}

#[test]
fn keepass_xml() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<KeePassFile><Meta><RecycleBinUUID>bin</RecycleBinUUID><Binaries><Binary ID="0">a2V5</Binary></Binaries></Meta>
<Root><Group><UUID>root</UUID><Name>Database</Name><Group><UUID>g</UUID><Name>Web &amp; more</Name><Entry>
<String><Key>Title</Key><Value>A &lt;b&gt;</Value></String>
<String><Key>UserName</Key><Value>me</Value></String>
<String><Key>Password</Key><Value ProtectInMemory="True">p&amp;&#x41;</Value></String>
<String><Key>Licence</Key><Value>X-1</Value></String>
<Binary><Key>k.bin</Key><Value Ref="0"/></Binary>
<Tags>a;b</Tags>
<History><Entry><String><Key>Password</Key><Value>before</Value></String></Entry></History>
</Entry></Group></Group></Root></KeePassFile>"#;
    let out = read(Format::KeepassXml, xml.as_bytes(), "export.xml");
    let item = find(&out, "A <b>");
    assert_eq!(value(item, "password"), json!("p&A"));
    assert_eq!(folder_of(&out, item), "Web & more");
    assert_eq!(own(item, "Licence"), (json!("X-1"), true));
    assert_eq!(own(item, "k.bin").0["size"], json!(3));
    assert_eq!(own(item, "Previous passwords").0, json!("before"));
    assert_eq!(item.tags, ["a", "b"]);
}

#[test]
fn dashlane() {
    let zip = zip_of(&[
        ("credentials.csv", b"username,username2,title,password,note,url,category,otpUrl\nme,alt,Site,pw,n,https://s.example,Web,\n"),
        ("securenotes.csv", b"title,note\nWifi code,1234\n"),
        ("payments.csv", b"type,account_name,account_holder,cc_number,code,expiration_month,expiration_year\ncredit_card,Card,A,4111111111111111,1,3,2027\n"),
        ("ids.csv", b"type,number,name,issue_date,expiration_date,place_of_issue,state\npassport,P1,A B,2020-01-02,2030-01-02,Oslo,\n"),
        ("wifi.csv", b"ssid,passphrase,name,note,hidden,encryptionType\nhome,secret,,,false,WPA2\n"),
    ]);
    let out = read(Format::Dashlane, &zip, "dashlane.zip");
    let site = find(&out, "Site");
    assert_eq!((value(site, "username"), folder_of(&out, site)), (json!("me"), "Web".into()));
    assert_eq!(own(site, "username2"), (json!("alt"), true));
    assert_eq!(value(find(&out, "Wifi code"), "content"), json!("1234"));
    assert_eq!(value(find(&out, "Card"), "expiration"), json!("2027-03"));
    let passport = out.items.iter().find(|i| i.schema == "passport").unwrap();
    assert_eq!((value(passport, "number"), value(passport, "expiration")), (json!("P1"), json!("2030-01-02")));
    let wifi = find(&out, "home");
    assert_eq!((value(wifi, "ssid"), value(wifi, "security")), (json!("home"), json!("WPA2")));
}

#[test]
fn proton() {
    let data = json!({"version": "1", "encrypted": false, "vaults": {"s": {"name": "Personal", "items": [
        {"state": 1, "aliasEmail": null, "pinned": true, "data": {"type": "login",
            "metadata": {"name": "Shop", "note": "n"},
            "content": {"itemUsername": "me", "itemEmail": "me@x.example", "password": "pw",
                        "urls": ["https://shop.example"], "totpUri": "", "passkeys": []},
            "extraFields": [{"fieldName": "Code", "type": "hidden", "data": {"content": "77"}}]}},
        {"state": 2, "aliasEmail": "a.b@alias.example", "data": {"type": "alias", "metadata": {"name": "Alias"}, "content": {}}}
    ]}}})
    .to_string();
    let zip = zip_of(&[("Proton Pass/data.json", data.as_bytes())]);
    for (bytes, name) in [(data.as_bytes(), "data.json"), (zip.as_slice(), "Proton Pass.zip")] {
        let out = read(Format::ProtonJson, bytes, name);
        let shop = find(&out, "Shop");
        assert_eq!((value(shop, "password"), own(shop, "email").0), (json!("pw"), json!("me@x.example")));
        assert_eq!(own(shop, "Code"), (json!("77"), true));
        assert!(shop.pinned);
        let alias = find(&out, "Alias");
        assert_eq!(alias.aliases, ["a.b@alias.example"]);
        assert!(alias.archived);
    }
    let csv = "type,name,url,email,username,password,note,totp,createTime,modifyTime,vault\n\
               login,Shop,https://shop.example,me@x.example,,pw,,,1,2,Personal\n";
    let out = read(Format::ProtonCsv, csv.as_bytes(), "p.csv");
    assert_eq!(value(&out.items[0], "username"), json!("me@x.example"));
}

#[test]
fn enpass() {
    let file = json!({"folders": [{"uuid": "p", "title": "Top"}, {"uuid": "c", "title": "Sub", "parent_uuid": "p"}],
        "items": [{"title": "Site", "category": "login", "folders": ["c"], "note": "n", "favorite": 1, "fields": [
            {"label": "Username", "type": "username", "value": "me"},
            {"label": "Password", "type": "password", "value": "pw", "history": [{"value": "old"}]},
            {"label": "Website", "type": "url", "value": "https://s.example"},
            {"label": "Second password", "type": "password", "value": "pw2"},
            {"label": "Gone", "type": "text", "value": "x", "deleted": 1}],
            "attachments": [{"name": "f", "data": "a2V5"}]}]})
    .to_string();
    let out = read(Format::Enpass, file.as_bytes(), "enpass.json");
    let item = find(&out, "Site");
    assert_eq!(folder_of(&out, item), "Top/Sub");
    assert_eq!((value(item, "password"), own(item, "Second password").0), (json!("pw"), json!("pw2")));
    assert_eq!(own(item, "Previous passwords").0, json!("old"));
    assert_eq!(own(item, "f").0["data"], json!("a2V5"));
}

#[test]
fn generic_csv_and_json_with_a_mapping() {
    let csv = "Host,Who,Secret,Box\nh.example,root,pw,rack 1\n";
    let pairs = |all: &[(&str, &str)]| all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mapping = Mapping {
        schema: "database".into(),
        fields: pairs(&[("Host", "hostname"), ("Who", "username"), ("Secret", "password"), ("Box", "title")]),
        ..Mapping::default()
    };
    assert_eq!(detect(csv.as_bytes(), "a.csv"), Some(Format::Csv));
    let out = import(Format::Csv, csv.as_bytes(), &Options { mapping: Some(&mapping), ..Options::default() }).unwrap();
    sound(&out);
    let item = find(&out, "rack 1");
    assert_eq!((value(item, "hostname"), value(item, "password")), (json!("h.example"), json!("pw")));

    let file = json!({"data": {"rows": [{"label": "Mine", "auth": {"user": "me", "pass": "pw"}, "n": 5}]}}).to_string();
    let mapping = Mapping {
        items: "/data/rows".into(),
        fields: pairs(&[("label", "title"), ("auth.pass", "password")]),
        ..Mapping::default()
    };
    assert_eq!(detect(file.as_bytes(), "a.json"), Some(Format::Json));
    let out =
        import(Format::Json, file.as_bytes(), &Options { mapping: Some(&mapping), ..Options::default() }).unwrap();
    sound(&out);
    let item = find(&out, "Mine");
    assert_eq!((value(item, "username"), value(item, "password")), (json!("me"), json!("pw")));
    assert_eq!(own(item, "n"), (json!("5"), true));

    let plain = json!([{"name": "Auto", "login": {"username": "u", "password": "p"}}]).to_string();
    let out = read(Format::Json, plain.as_bytes(), "a.json");
    assert_eq!(value(find(&out, "Auto"), "password"), json!("p"));
}

#[test]
fn otpauth_addresses() {
    let text = "otpauth://totp/Acme:me?secret=JBSWY3DPEHPK3PXP&issuer=Acme\n\notpauth://hotp/two?secret=JBSWY3DPEHPK3PXP&counter=4\n";
    let out = read(Format::Otpauth, text.as_bytes(), "otp.txt");
    let first = find(&out, "Acme (me)");
    assert_eq!((value(first, "secret"), value(first, "period")), (json!("JBSWY3DPEHPK3PXP"), json!(30)));
    assert!(Otp::parse_uri(value(first, "uri").as_str().unwrap()).is_ok());
    let second = find(&out, "two");
    assert_eq!((value(second, "type"), value(second, "counter")), (json!("HOTP"), json!(4)));
}

#[test]
fn ssh_keys() {
    let public = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f me@host\n";
    let out = read(Format::SshKey, public.as_bytes(), "id_ed25519.pub");
    let item = find(&out, "me@host");
    assert_eq!(value(item, "algorithm"), json!("Ed25519"));
    assert!(value(item, "fingerprint").as_str().unwrap().starts_with("SHA256:"));

    // An OpenSSH private key carries its public key in the clear.
    let string = |out: &mut Vec<u8>, s: &[u8]| {
        out.extend((s.len() as u32).to_be_bytes());
        out.extend(s);
    };
    let blob = BASE64_STANDARD.decode(public.split(' ').nth(1).unwrap()).unwrap();
    let mut data = b"openssh-key-v1\0".to_vec();
    for part in [&b"none"[..], b"none", b""] {
        string(&mut data, part);
    }
    data.extend(1u32.to_be_bytes());
    string(&mut data, &blob);
    let private = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
        BASE64_STANDARD.encode(data)
    );
    let other = read(Format::SshKey, private.as_bytes(), "id_ed25519");
    let key = find(&other, "id_ed25519");
    assert_eq!(value(key, "private-key"), json!(private));
    assert_eq!(value(key, "fingerprint"), value(item, "fingerprint"));
}

use base64::{Engine, prelude::BASE64_STANDARD};

const P12: &str = "\
MIIEFwIBAzCCA8UGCSqGSIb3DQEHAaCCA7YEggOyMIIDrjCCAkoGCSqGSIb3DQEHBqCCAjswggI3AgEAMIICMAYJKoZIhvcNAQcB\
MF8GCSqGSIb3DQEFDTBSMDEGCSqGSIb3DQEFDDAkBBBgzUmlkbmv0ZdwJj8lO1ecAgIIADAMBggqhkiG9w0CCQUAMB0GCWCGSAFl\
AwQBKgQQzl+iYud3XwL+QwuKbxevxYCCAcAXxPEmi5c0z13xyHdHUT1lLX3TUiK3EJ09llKsBxwRVRuq7egmAkZEQVrr0SOh2XIR\
XJ5a6rDQ3HZfHOlAC1knUx9Hvf4bsPss7t8qlgr892AGjee2jaCQyfK43ysOmSwXQn8qIrrE1WRwJHGEyrhbGs6VEVkvG5teogO/\
gUOoKUjKMaq4zYabGfebsbrz9z0idf9dvr7kVvbMFI0ypfut05VtISRqannc0WNV5hvURRrx2dyHOAD9/pIKQ/vocyqLqVcFh+uD\
Jq9JbfqEceAnFSAI3m0qZOGY7PdqTWopRwbdn+W5uizeGXmxjLIoxavClZSxPSwIreBmiMU18J+yHz3N8RjETY/Ykg+8TxntbBLd\
beHsclMj5Ni5F2eNq49AMz30OoFY+fE9ibvcB9UGBcbD/k44329mjliBjmrr2+UfYYOa9tNNhhLqzlMwpD41ie9Gc01bdtUutYwa\
7r1VTP/4D0yWl64b7OWme5/BVwdGOatunZR5LECnDld9b3f1fKLkVnKre8vfkXg+hG0g3CXk8Uc5+zXLOn+g9NpqIiLXIkeLMCqA\
yhpZBsp8lkke6LZnb+dx/HBMpeeE6KsvMIIBXAYJKoZIhvcNAQcBoIIBTQSCAUkwggFFMIIBQQYLKoZIhvcNAQwKAQKggfcwgfQw\
XwYJKoZIhvcNAQUNMFIwMQYJKoZIhvcNAQUMMCQEEGCLm1oT4vZit6kdh6v+HjcCAggAMAwGCCqGSIb3DQIJBQAwHQYJYIZIAWUD\
BAEqBBCltXgtRyaIwf3UH0BkvOkDBIGQVjumsq2GQ5PH7mTHgytDc0H+HF1LieXe+/m9wtIomvu0HHFpUKXyCj7C1vHBSqJ+CjxI\
LWuMMAxZzZbfZPTFzgYxsh8PXknL+31fvMyRlYmG1T2VWZAvumVUyR0Q2F9AnlVeWDWAR2XPjnA23DbdWm0VTO+vY4wc9UEkv1tA\
1N/ZYZoYrbFwo7G47q/8DCHIMTgwEQYJKoZIhvcNAQkUMQQeAgBhMCMGCSqGSIb3DQEJFTEWBBSWUV0NCo/J1ZOxf7k1aU4gjPZa\
JjBJMDEwDQYJYIZIAWUDBAIBBQAEIH5Mz5uh3GroL3bPIn9dkzZoKGz1m9O5eITSUyOy6iZtBBC3OvKYUiUpXdtlYC7Pf03RAgII\
AA==\
";

#[test]
fn pem_and_pkcs12() {
    let block = |label: &str, body: &str| format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----\n");
    let file = block("CERTIFICATE", "AAAA") + &block("CERTIFICATE", "BBBB") + &block("PRIVATE KEY", "CCCC");
    let out = read(Format::Pem, file.as_bytes(), "server.pem");
    assert_eq!(out.items.len(), 1);
    let item = find(&out, "server");
    assert_eq!(value(item, "certificate"), json!(block("CERTIFICATE", "AAAA")));
    assert_eq!(value(item, "chain"), json!([block("CERTIFICATE", "BBBB")]));
    assert_eq!(value(item, "private-key"), json!(block("PRIVATE KEY", "CCCC")));

    // A self-signed certificate and its key, password `pw`, made with `openssl pkcs12 -export`.
    let p12 = BASE64_STANDARD.decode(P12).unwrap();
    assert_eq!(detect(&p12, "a.p12"), Some(Format::Pkcs12));
    let with = |password| import(Format::Pkcs12, &p12, &Options { filename: "a.p12", password, ..Options::default() });
    assert_eq!(with(None).unwrap_err(), ImportError::NeedsPassword);
    assert!(matches!(with(Some("no")), Err(ImportError::Invalid(_))));
    let out = with(Some("pw")).unwrap();
    sound(&out);
    let item = find(&out, "a");
    assert!(value(item, "certificate").as_str().unwrap().starts_with("-----BEGIN CERTIFICATE-----\n"));
    assert!(value(item, "private-key").as_str().unwrap().starts_with("-----BEGIN PRIVATE KEY-----\n"));
}

#[test]
fn environment_files() {
    let file = "# c\nexport A=1\nB=\"two\\nlines\"\nC='it'\\''s $x' \nD=x # comment\nE=\"multi\nline\"\n";
    let out = read(Format::Env, file.as_bytes(), ".env.production");
    let item = &out.items[0];
    assert_eq!(value(item, "environment"), json!("production"));
    assert_eq!(
        value(item, "variables"),
        json!({"A": "1", "B": "two\nlines", "C": "it's $x", "D": "x", "E": "multi\nline"})
    );
}

#[test]
fn pass_and_gopass() {
    let entry = "pw\nuser: me\nurl: https://x.example\nPIN: 9\notpauth://totp/x?secret=JBSWY3DPEHPK3PXP\nfree text\n";
    let out = read(Format::Pass, entry.as_bytes(), "web/x.example.gpg");
    let item = find(&out, "x.example");
    assert_eq!((value(item, "password"), value(item, "username")), (json!("pw"), json!("me")));
    assert_eq!((folder_of(&out, item), value(item, "notes")), ("web".into(), json!("free text")));
    assert_eq!(own(item, "PIN"), (json!("9"), true));

    let out = pass_entries([("a/github.com/me", "s\n"), ("a/b", "GOPASS-SECRET-1.0\npassword: s2\n\nbody")]).unwrap();
    sound(&out);
    let site = find(&out, "me");
    assert_eq!((value(site, "username"), value(site, "websites")), (json!("me"), json!(["https://github.com"])));
    assert_eq!(value(find(&out, "b"), "password"), json!("s2"));
    assert_eq!(out.folders.iter().filter(|f| f.title == "a").count(), 1);
}

#[test]
fn hostile_input_is_refused_without_panicking() {
    let junk: &[&[u8]] = &[
        b"",
        b"\0\xff\xfe",
        b"{",
        b"[1,2]",
        b"PK\x03\x04garbage",
        b"\x03\xd9\xa2\x9a",
        b"<KeePassFile><Root>",
        b"<!DOCTYPE x [<!ENTITY a \"aaaa\">]><KeePassFile>&a;</KeePassFile>",
        b"-----BEGIN CERTIFICATE-----\nno end",
        b"-----BEGIN ",
        b"ssh-rsa !!!",
        b"otpauth://totp/x",
        b"a,b\n\"unterminated",
        &[b'['; 100_000],
    ];
    for format in Format::ALL {
        for bytes in junk {
            let _ = detect(bytes, "x");
            let options = Options { filename: "x", password: Some("p"), ..Options::default() };
            let _ = import(*format, bytes, &options);
        }
    }
    let deep = "<KeePassFile><Root>".to_owned() + &"<Group>".repeat(100_000);
    assert!(matches!(import(Format::KeepassXml, deep.as_bytes(), &Options::default()), Err(ImportError::TooLarge(_))));
    // Every cut and every changed byte of a real header.
    let database = database();
    let options = Options { password: Some("p"), ..Options::default() };
    for at in 0..200 {
        assert!(import(Format::Kdbx, &database[..at], &options).is_err());
        let mut changed = database.clone();
        changed[at] ^= 0xff;
        assert!(import(Format::Kdbx, &changed, &options).is_err());
    }
}

#[test]
fn limits_hold() {
    let huge = vec![b'a'; MAX_INPUT + 1];
    assert!(matches!(import(Format::Csv, &huge, &Options::default()), Err(ImportError::TooLarge(_))));

    // A small file that unpacks to more than is allowed.
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("export.data", SimpleFileOptions::default()).unwrap();
    let block = vec![b' '; 1 << 20];
    for _ in 0..=MAX_UNPACKED >> 20 {
        zip.write_all(&block).unwrap();
    }
    let bomb = zip.finish().unwrap().into_inner();
    assert!(bomb.len() < MAX_UNPACKED / 100);
    assert!(matches!(import(Format::OnePux, &bomb, &Options::default()), Err(ImportError::TooLarge(_))));

    let rows = "name,url,username,password\n".to_owned() + &"a,b,c,d\n".repeat(20_001);
    assert!(matches!(import(Format::Chrome, rows.as_bytes(), &Options::default()), Err(ImportError::TooLarge(_))));
    let long = format!("name,url,username,password\na,b,c,{}\n", "x".repeat((1 << 20) + 1));
    assert!(matches!(import(Format::Chrome, long.as_bytes(), &Options::default()), Err(ImportError::TooLarge(_))));

    // Key settings that would take gigabytes.
    let mut database = database();
    let at = database.windows(14).position(|w| w[..1] == *b"M" && w[1..5] == 8u32.to_le_bytes()).unwrap();
    database[at + 5..at + 13].copy_from_slice(&(u64::MAX / 2).to_le_bytes());
    let result = import(Format::Kdbx, &database, &Options { password: Some("p"), ..Options::default() });
    assert!(matches!(result, Err(ImportError::TooLarge(_))), "{result:?}");
}

/// A value the source hid stays hidden, whatever its name suggests.
#[test]
fn a_hidden_bitwarden_field_named_notes_is_not_a_note() {
    let file = br#"{"encrypted":false,"items":[{"type":1,"name":"a","login":{"username":"u"},
        "fields":[{"name":"Notes","value":"hunter2","type":1}]}]}"#;
    let got = import(Format::Bitwarden, file, &Options::default()).unwrap();
    let item = &got.items[0];
    assert!(item.value("notes").is_none() && item.tags.is_empty());
    assert!(item.custom.iter().any(|def| def.is_secret()));
}
