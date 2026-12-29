use super::*;
use passcloud_core::{Attachment, FieldType, Relation, check_value, field_types};

const RECORD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const TODAY: i64 = 20_000;

fn attachment(name: &str, media_type: &str) -> Value {
    Attachment {
        id: RECORD.parse().unwrap(),
        series: RECORD.parse().unwrap(),
        name: name.into(),
        media_type: media_type.into(),
        size: 3,
        sha3: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
        added: 12_000,
    }
    .value()
}

/// Each nonvirtual type has an explicit catalog example, including the compound formats.
pub(crate) fn catalog_sample(kind: &FieldType) -> Value {
    if kind.storage == Storage::Computed {
        return Value::Null;
    }
    let point = || json!({"latitude": "45.50", "longitude": "-122.60"});
    let next_point = || json!({"latitude": "45.51", "longitude": "-122.60"});
    let pem = "-----BEGIN CERTIFICATE-----\nZXhhbXBsZQ==\n-----END CERTIFICATE-----";
    match kind.id {
        // Basic
        "short-text" => json!("two words"),
        "long-text" => json!("line one\n  line two \n"),
        "rich-text" | "markdown" => json!("# Heading\n\n**Bold**"),
        "code" => json!("fn main() {\n    println!(\"sample\");\n}"),
        "integer" => json!(u64::MAX),
        "big-integer" => json!("00018446744073709551616"),
        "decimal" | "floating-point" => json!("19.90"),
        "boolean" => json!(false),
        "tri-state" => json!("unknown"),
        "uuid" => json!("00000000-0000-4000-8000-000000000001"),
        "identifier" => json!("000042"),
        "json" => json!("{\"ok\":false,\"count\":2}"),
        "yaml" => json!("name: sample\nitems:\n  - a\n"),
        "xml" => json!("<sample name=\"test\"/>"),
        "csv" => json!("name,value\nport,443\n"),
        "array" => json!(["0042", "19.90", {"nested": [true, 0, null]}, "", false]),
        "object" => json!({"timeout": 3, "features": ["search", "edit"], "revision": "2"}),
        "key-value-pairs" => json!({"name": "Sample", "options": {"enabled": true, "count": 2}}),
        "binary" | "pkcs12-container" => json!("ZXhhbXBsZQ=="),
        "null" => Value::Null,
        // Credentials
        "username" => json!("sample-user"),
        "email-username" | "email-address" => json!("sample+work@example.com"),
        "password" | "application-password" => json!("sample! password  "),
        "passphrase" => json!("sample  word  phrase"),
        "pin" | "card-verification-code" => json!("042"),
        "security-question" => json!({"question": "Example question?", "answer": "sample answer"}),
        "recovery-code" => json!("0000-42AB"),
        "recovery-code-set" => json!(["0000-42AB", {"text": "0000-43AB", "done": true}]),
        "totp-secret" | "hotp-secret" => json!("JBSWY3DPEHPK3PXP"),
        "otp-provisioning-uri" => json!("otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP"),
        "passkey" => json!({"rpId": "example.com", "credentialId": "AQID", "transports": ["internal"]}),
        "hardware-security-key" => {
            json!({"manufacturer": "Example", "serial": "0042", "registrations": ["example.com"]})
        }
        "api-key" => json!("test_api_key"),
        "api-secret" => json!("test_api_secret"),
        "bearer-token" | "oauth-access-token" | "oauth-refresh-token" | "session-token" => json!("test-only-token"),
        "oauth-client-id" => json!("example-client"),
        "oauth-client-secret" => json!("test-only-client-secret"),
        "jwt" => json!("eyJhbGciOiJub25lIn0.eyJzdWIiOiJleGFtcGxlIn0."),
        "http-authentication" => json!({"scheme": "Basic", "username": "sample", "password": "test-only"}),
        "cookie" => json!("session=test; Secure; SameSite=Lax"),
        "license-key" | "activation-code" | "invitation-code" => json!("0000-EXAMPLE-0042"),
        "sso-provider" => json!("Example Identity"),
        "sign-in-method" => json!("Password"),
        "digital-signature" => json!({"algorithm": "Ed25519", "signature": "AQID"}),
        // Opaque key material. These fixtures do not contain usable private keys.
        "ssh-private-key" => {
            json!("-----BEGIN OPENSSH PRIVATE KEY-----\nZXhhbXBsZQ==\n-----END OPENSSH PRIVATE KEY-----")
        }
        "ssh-public-key" => json!("ssh-ed25519 ZXhhbXBsZQ== sample@example.com"),
        "ssh-key-fingerprint" => json!("SHA256:ZXhhbXBsZQ"),
        "pem" | "x509-certificate" => json!(pem),
        "pgp-private-key" => {
            json!("-----BEGIN PGP PRIVATE KEY BLOCK-----\nZXhhbXBsZQ==\n-----END PGP PRIVATE KEY BLOCK-----")
        }
        "pgp-public-key" => {
            json!("-----BEGIN PGP PUBLIC KEY BLOCK-----\nZXhhbXBsZQ==\n-----END PGP PUBLIC KEY BLOCK-----")
        }
        "certificate-chain" => json!([pem, pem.replace("ZXhhbXBsZQ==", "aXNzdWVy")]),
        "certificate-signing-request" => {
            json!("-----BEGIN CERTIFICATE REQUEST-----\nZXhhbXBsZQ==\n-----END CERTIFICATE REQUEST-----")
        }
        "symmetric-encryption-key" => json!("ZXhhbXBsZQ=="),
        "asymmetric-key-pair" => json!({"public": "example public material", "private": "example private material"}),
        "cryptographic-hash" => json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        "fingerprint" => json!("FF:00:42:20"),
        "cryptocurrency-private-key" | "cryptocurrency-public-key" => json!("example-key-material"),
        "wallet-address" => json!("bc1qexample"),
        "mnemonic-recovery-phrase" => json!("example mnemonic never unlocks anything"),
        "extended-public-key" => json!("xpub-example"),
        "extended-private-key" => json!("xprv-example"),
        "derivation-path" => json!("m/84'/0'/0'/0/42"),
        // Network
        "url" => json!("https://example.com:8443/a?b=c"),
        "uri" => json!("urn:example:sample"),
        "domain" => json!("example.com"),
        "hostname" => json!("localhost"),
        "ipv4-address" => json!("192.0.2.42"),
        "ipv6-address" => json!("2001:db8::42"),
        "cidr-range" => json!("192.0.2.0/24"),
        "mac-address" => json!("02:00:00:00:00:42"),
        "port" => json!(443),
        "protocol" => json!("HTTPS"),
        "network-endpoint" => json!({"host":"example.com","port":443,"protocol":"HTTPS","tls":{"alpn":["h2"]}}),
        "connection-string" => json!("postgresql://sample:test@example.com:5432/example"),
        "database-connection" => {
            json!({"host":"example.com","port":5432,"database":"sample","username":"user","password":"test"})
        }
        "ssh-connection" => json!({"host":"example.com","port":22,"username":"sample"}),
        "vpn-configuration" => json!("[Interface]\nAddress = 192.0.2.42/32"),
        "proxy-configuration" => json!({"host":"example.com","port":3128,"username":"sample","password":"test"}),
        "dns-record" => json!({"name":"example.com","type":"A","value":"192.0.2.42","ttl":3600}),
        "http-header" => json!({"name":"Accept","value":"application/json"}),
        "http-headers" => json!([{"name":"X-Sample","value":"first"},{"name":"X-Sample","value":"second"}]),
        "environment-variable" => json!({"APP_PORT":"0042"}),
        "environment-variable-set" => json!({"APP_PORT":"8080","APP_ENABLED":"false"}),
        "file-path" => json!("/etc/example/config.toml"),
        "network-share" => json!("smb://example.com/shared"),
        "container-image" => json!("registry.example.com/app:1.2.0"),
        "git-repository" => json!("git@example.com:sample/project.git"),
        "cloud-resource-identifier" => json!("arn:aws:s3:::example-bucket"),
        "wi-fi-ssid" => json!(" Guest Wi-Fi "),
        "wi-fi-authentication" => json!("WPA3-Personal"),
        "wi-fi-credential" => json!("test-only wifi passphrase"),
        // Identity
        "full-name" | "cardholder-name" => json!("Ana María López"),
        "given-name" | "preferred-name" => json!("Ana"),
        "middle-name" => json!("María"),
        "family-name" => json!("López"),
        "name-prefix" => json!("Dr."),
        "name-suffix" => json!("Jr."),
        "telephone-number" => json!("+1 (202) 555-0100"),
        "address" => {
            json!({"street":"10 Example St\nUnit 2","city":"Boston","region":"MA","postalCode":"02108","country":"US"})
        }
        "street-address" => json!("10 Example St\nUnit 2"),
        "city" => json!("Montréal"),
        "state-or-province" => json!("Québec"),
        "postal-code" => json!("02108"),
        "country" | "nationality" => json!("CA"),
        "language" => json!("fr-CA"),
        "birth-date" => json!("1990-08-19"),
        "government-identifier" | "passport-number" | "driver-license-number" => json!("EX000042"),
        "social-security-number" => json!("000-00-0042"),
        "tax-identifier" => json!("00-0000042"),
        "membership-number" | "employee-number" | "bank-account-number" | "routing-number" => json!("000000042"),
        // Financial
        "currency-amount" => json!("19.90"),
        "currency" => json!("CAD"),
        "credit-card-number" | "debit-card-number" => json!("4111 1111 1111 1111"),
        "card-expiration" | "month-and-year" => json!("2027-03"),
        "card-issuer" => json!("Example Bank"),
        "iban" => json!("GB82 WEST 1234 5698 7654 32"),
        "swift-bic" => json!("DEUTDEFF"),
        "sort-code" => json!("00-04-02"),
        "cryptocurrency-amount" => json!("0.00000001"),
        "percentage" => json!("25"),
        "interest-rate" => json!("-0.25"),
        "recurring-cost" => json!({"amount":"19.90","currency":"USD","interval":"month"}),
        // Time
        "date" | "expiration-date" | "renewal-date" => json!("2027-03-01"),
        "time" => json!("13:45:01"),
        "date-and-time" | "timestamp" | "reminder" => json!("2027-03-01T13:45:01+01:00"),
        "year" => json!(2027),
        "date-range" => json!({"start":"2027-03-01","end":"2027-03-15"}),
        "time-range" => json!({"start":"23:00","end":"03:00"}),
        "duration" | "rotation-interval" => json!(93_600),
        "timezone" => json!("Europe/Paris"),
        "recurrence" => json!("FREQ=WEEKLY;BYDAY=MO"),
        // Selection
        "single-choice" | "radio-selection" | "single-choice-cards" => json!("blue"),
        "multiple-choice" | "checkbox-selection" | "multiple-choice-cards" => json!(["blue", "red"]),
        "hierarchical-selection" => json!("parent/child"),
        "tags" => json!(["personal", "do not disclose"]),
        "status" => json!("Active"),
        "priority" => json!("High"),
        "category" => json!("Infrastructure"),
        "slider" | "progress" => json!("25"),
        "range" => json!({"min":"1.20","max":"9.80"}),
        "rating" => json!(4),
        "score" => json!("92.75"),
        "severity" => json!("Critical"),
        "risk-level" => json!("Moderate"),
        "measurement" | "length" => json!("12.50"),
        "weight" => json!("0.0625"),
        "temperature" => json!("-40.0"),
        "storage-capacity" => json!("1024"),
        "bandwidth" => json!("100.0"),
        "color" => json!("#5b40ec"),
        "icon" => json!("shield"),
        "emoji" => json!("👩🏽‍💻"),
        // Geographic
        "coordinates" | "geographic-point" => point(),
        "location" => json!({"name":"Example","latitude":"45.50","longitude":"-122.60"}),
        "geographic-path" => json!([point(), next_point()]),
        "geographic-polygon" => json!([point(), next_point(), {"latitude":"45.51","longitude":"-122.61"}, point()]),
        "geographic-collection" => json!([point(), {"kind":"path","points":[point(), next_point()]}]),
        "geohash" => json!("c20fbr"),
        "plus-code" => json!("84QVG9F5+WX"),
        "elevation" => json!("-12.50"),
        // Attachment/inline multimedia
        "file" | "binary-object" => attachment("sample.bin", "application/octet-stream"),
        "multiple-files" => json!([attachment("sample.txt", "text/plain"), attachment("other.pdf", "application/pdf")]),
        "image" | "drawing" | "signature" | "photograph" | "screenshot" => attachment("sample.png", "image/png"),
        "image-gallery" => json!([attachment("image.png", "image/png"), attachment("image.jpg", "image/jpeg")]),
        "pdf" | "document-scan" => attachment("sample.pdf", "application/pdf"),
        "document" => attachment("sample.txt", "text/plain"),
        "audio" | "voice-note" => attachment("sample.wav", "audio/wav"),
        "video" => attachment("sample.mp4", "video/mp4"),
        "ocr-text" => json!("Scanned record\nReference: 00042"),
        "barcode" => json!("004200000000"),
        "qr-code" => json!("https://example.com/sample"),
        "digital-certificate-file" => attachment("sample.pem", "application/x-pem-file"),
        "configuration-file" => attachment("sample.toml", "text/plain"),
        "archive" => attachment("sample.zip", "application/zip"),
        // References use the picker payload. Field targets are retained by RecordDraft.
        "emergency-contact"
        | "financial-institution"
        | "record-reference"
        | "one-to-one"
        | "many-to-one"
        | "polymorphic-reference"
        | "self-reference"
        | "parent-child"
        | "credential-reference"
        | "attachment-reference"
        | "field-reference" => json!(RECORD),
        "one-to-many" | "many-to-many" => json!([RECORD, OTHER]),
        // Composites
        "field-group" => json!({"name":"Primary","enabled":false}),
        "repeater" | "repeating-section" => {
            json!([{"name":"Primary","enabled":false},{"name":"Backup","enabled":true}])
        }
        "dynamic-object" => json!({"enabled":false,"details":{"revision":2}}),
        "dictionary" => json!({"a":"first","b":["second","alternate"]}),
        "content-builder" => json!([{"type":"text","body":"Sample"},{"type":"unsupported","values":[2,false]}]),
        "table" => json!([{"name":"Sample","count":2},{"name":"Other","count":0}]),
        "checklist" => json!([{"text":"First","done":false},{"text":"Second","done":true}]),
        "ordered-list" | "unordered-list" => json!(["second", "first", "second"]),
        "tree" => json!("{\"id\":\"root\",\"children\":[{\"id\":\"leaf\"}]}"),
        "matrix" => json!("[[1,0],[0,1]]"),
        "variant" => json!({"type":"toggle","settings":{"enabled":false}}),
        id => panic!("Missing catalog sample for {id}"),
    }
}

#[test]
fn catalog_values_can_be_edited_or_are_explicitly_kept_or_virtual() {
    assert_eq!(field_types().len(), 267);
    let mut counts = [0; 3];
    for kind in field_types() {
        let value = catalog_sample(kind);
        let mut def = FieldDef::new("sample", kind.label, kind.id);
        if kind.storage == Storage::Reference {
            def.relation = Some(Relation { many: value.is_array(), ..Relation::default() });
        }
        match kind.id {
            "field-group" | "repeater" | "repeating-section" => {
                def.fields =
                    vec![FieldDef::new("name", "Name", "short-text"), FieldDef::new("enabled", "Enabled", "boolean")];
            }
            "single-choice"
            | "radio-selection"
            | "single-choice-cards"
            | "multiple-choice"
            | "checkbox-selection"
            | "multiple-choice-cards" => def.options.choices = vec!["red".into(), "blue".into()],
            _ => {}
        }
        let editor = shape(&def);
        match kind.storage {
            Storage::Computed => {
                counts[0] += 1;
                let stale = json!({"result": 3});
                assert_eq!(editor, Shape::Computed, "{}", kind.id);
                assert!(to_draft(&editor, &stale).is_null(), "{}", kind.id);
                assert!(from_draft(&editor, &def, &stale).is_null(), "{}", kind.id);
                continue;
            }
            _ if matches!(kind.id, "null" | "passkey" | "hardware-security-key" | "digital-signature") => {
                counts[1] += 1;
                assert!(matches!(editor, Shape::Kept(_)), "{}", kind.id);
                assert_eq!(to_draft(&editor, &value), value, "{}", kind.id);
            }
            _ => {
                counts[2] += 1;
                assert!(!matches!(editor, Shape::Kept(_) | Shape::Computed), "{}", kind.id);
                assert_ne!(to_draft(&editor, &value), to_draft(&editor, &Value::Null), "{}", kind.id);
            }
        }
        let held = from_draft(&editor, &def, &to_draft(&editor, &value));
        assert_eq!(held, value, "{}", kind.id);
        assert_eq!(check_value(&def, &held, TODAY), Vec::<String>::new(), "{}", kind.id);
    }
    assert_eq!(counts, [24, 4, 239]);
}

#[test]
fn textarea_table_saves_only_valid_lists() {
    let def = FieldDef::new("table", "Table", "table");
    let editor = shape(&def);
    let input = json!("[{\"name\":\"Sample\",\"count\":0}]");
    let held = from_draft(&editor, &def, &input);
    assert_eq!(held, json!([{"name":"Sample","count":0}]));
    for invalid in ["[{", "{}", "null", "\"\""] {
        let held = from_draft(&editor, &def, &json!(invalid));
        assert!(!check_value(&def, &held, TODAY).is_empty(), "{invalid}");
    }
    let mut typed_columns = def.clone();
    typed_columns.fields.push(FieldDef::new("count", "Count", "integer"));
    assert_eq!(from_draft(&shape(&typed_columns), &typed_columns, &json!([{"count":"2"}])), json!([{"count":2}]));
}

#[test]
fn repeated_values_keep_each_declared_storage_type() {
    for (kind, input, expected) in [
        ("boolean", json!(["yes", "false", ""]), json!([true, false])),
        ("tri-state", json!(["no", "unknown", "true"]), json!([false, "unknown", true])),
        ("rating", json!(["1", "5"]), json!([1, 5])),
        ("progress", json!(["0.00", "19.90"]), json!(["0.00", "19.90"])),
        ("object", json!(["{\"count\":2}", "{}"]), json!([{"count":2}, {}])),
        ("array", json!(["[false]", "[1,2]"]), json!([[false], [1, 2]])),
        ("json", json!(["{\"count\":2}", "false"]), json!(["{\"count\":2}", "false"])),
    ] {
        let mut def = FieldDef::new("sample", "Sample", kind);
        def.repeated = true;
        let editor = shape(&def);
        let held = from_draft(&editor, &def, &input);
        assert_eq!(held, expected, "{kind}");
        assert_eq!(from_draft(&editor, &def, &to_draft(&editor, &held)), held, "{kind}");
        assert!(check_value(&def, &held, TODAY).is_empty(), "{kind}");
    }
    let mut def = FieldDef::new("sample", "Sample", "boolean");
    def.repeated = true;
    let invalid = from_draft(&shape(&def), &def, &json!(["unknown"]));
    assert!(!check_value(&def, &invalid, TODAY).is_empty());
}

#[test]
fn editing_a_part_preserves_unknown_data_and_unchecked_is_not_missing() {
    let mut def = FieldDef::new("group", "Group", "field-group");
    def.fields = vec![
        FieldDef::new("enabled", "Enabled", "boolean"),
        FieldDef::new("verified", "Verified", "tri-state"),
        FieldDef::new("label", "Label", "short-text"),
    ];
    let editor = shape(&def);
    let mut held = json!({"verified":false,"extra":{"keep":[1,"2",false]},"unset":null,"label":"before"});
    let mut draft = to_draft(&editor, &held);
    draft["label"] = json!("after");
    held["label"] = json!("after");
    assert_eq!(from_draft(&editor, &def, &draft), held);
    draft["enabled"] = json!(false);
    held["enabled"] = json!(false);
    assert_eq!(from_draft(&editor, &def, &draft), held);
}

#[test]
fn untyped_inputs_preserve_json_and_literal_text_without_coercion() {
    for (kind, input, expected) in [
        (
            "array",
            json!(["19.90", "\"19.90\"", "null", "0042", "{\"x\":[true]}"]),
            json!([19.90, "19.90", null, "0042", {"x":[true]}]),
        ),
        (
            "dynamic-object",
            json!([{"name":"x","value":"{\"keep\":[0,false]}"},{"name":"label","value":"  Sample  "}]),
            json!({"x":{"keep":[0,false]},"label":"  Sample  "}),
        ),
        (
            "http-headers",
            json!([{"name":"X-Count","value":"\"001\"","metadata":{"version":2}}]),
            json!([{"name":"X-Count","value":"001","metadata":{"version":2}}]),
        ),
        ("tags", json!("[\"a,b\",\" blue \" ]"), json!(["a,b", " blue "])),
    ] {
        let def = FieldDef::new("sample", "Sample", kind);
        let editor = shape(&def);
        let held = from_draft(&editor, &def, &input);
        assert_eq!(held, expected, "{kind}");
        assert_eq!(from_draft(&editor, &def, &to_draft(&editor, &held)), held, "{kind}");
    }
}

#[test]
fn json_source_and_decimal_precision_remain_editable_text() {
    for (kind, typed) in
        [("json", " { \"count\": 2 } "), ("decimal", "19.90"), ("big-integer", "00018446744073709551616")]
    {
        let def = FieldDef::new("sample", "Sample", kind);
        assert_eq!(from_draft(&shape(&def), &def, &json!(typed)), json!(typed));
    }
}

#[test]
fn durations_are_typed_in_days_and_hours() {
    assert_eq!(parse_duration("90d"), Some(7_776_000));
    assert_eq!(parse_duration("1d 2h, 3m 4s"), Some(93_784));
    assert_eq!(parse_duration("45"), Some(45));
    for bad in ["", ",", "d", "1x", "1d2", "1 2h", "1,2h", "99999999999999999999d"] {
        assert_eq!(parse_duration(bad), None, "{bad}");
    }
    assert_eq!(format_duration(93_784), "1d 2h 3m 4s");
    assert_eq!(format_duration(0), "0s");
}

#[test]
fn every_built_in_template_field_opens_blank_without_saving_a_value() {
    for schema in passcloud_core::builtins() {
        for def in &schema.fields {
            let shape = shape(def);
            assert!(from_draft(&shape, def, &to_draft(&shape, &Value::Null)).is_null(), "{}/{}", schema.id, def.id);
        }
    }
}
