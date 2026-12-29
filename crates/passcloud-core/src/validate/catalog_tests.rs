use std::collections::BTreeSet;

use serde_json::json;

use super::{FieldDef, Format, MAX_ITEMS, Storage, check_value};
use crate::{date::days, field_types::field_types};

#[test]
#[rustfmt::skip]
fn documented_catalog_formats() {
    let today = days(2027, 1, 1);
    let mut covered = BTreeSet::new();
    let mut check = |ids: &[&'static str], storage, format, good: serde_json::Value, bad: serde_json::Value| {
        for &id in ids {
            let def = FieldDef::new(id, id, id);
            assert!(covered.insert(id), "duplicate fixtures for {id}");
            assert_eq!((def.storage(), def.field_type().format), (storage, format), "{id}");
            for value in good.as_array().unwrap() {
                let problems = check_value(&def, value, today);
                assert!(problems.is_empty(), "{id} refused {value}: {problems:?}");
            }
            for value in bad.as_array().unwrap() {
                assert!(!check_value(&def, value, today).is_empty(), "{id} accepted {value}");
            }
        }
    };
    macro_rules! cases {
        ($storage:ident / $format:ident, $good:tt, $bad:tt; $($id:literal),+ $(,)?) => {
            check(&[$($id),+], Storage::$storage, Format::$format, json!($good), json!($bad));
        };
    }

    cases!(Text / Any, ["0042", " café / 2.0 ", "example.test:group/repo.git"], [42, true, {"id": "0042"}];
        "short-text", "identifier", "username", "password", "passphrase", "recovery-code", "totp-secret", "hotp-secret",
        "application-password", "api-key", "api-secret", "bearer-token", "oauth-client-id", "oauth-client-secret",
        "oauth-access-token", "oauth-refresh-token", "session-token", "license-key", "activation-code", "invitation-code",
        "sso-provider", "sign-in-method", "ssh-key-fingerprint", "symmetric-encryption-key", "cryptographic-hash",
        "fingerprint", "cryptocurrency-private-key", "cryptocurrency-public-key", "wallet-address", "extended-public-key",
        "extended-private-key", "derivation-path", "protocol", "connection-string", "file-path", "network-share",
        "container-image", "git-repository", "cloud-resource-identifier", "wi-fi-ssid", "wi-fi-authentication",
        "wi-fi-credential", "full-name", "given-name", "middle-name", "family-name", "preferred-name", "name-prefix",
        "name-suffix", "telephone-number", "city", "state-or-province", "postal-code", "country", "nationality", "language",
        "government-identifier", "social-security-number", "tax-identifier", "passport-number", "driver-license-number",
        "membership-number", "employee-number", "cardholder-name", "card-issuer", "bank-account-number", "routing-number",
        "sort-code", "recurrence", "single-choice", "radio-selection", "hierarchical-selection", "single-choice-cards",
        "status", "priority", "category", "severity", "risk-level", "icon", "emoji", "geohash", "plus-code", "barcode", "qr-code"
    );
    cases!(LongText / Any, [" imported text\n  indented\né\n"], [3, ["line one", "line two"], {"text": "line"}];
        "long-text", "rich-text", "markdown", "code", "yaml", "xml", "csv", "jwt", "cookie", "ssh-private-key", "ssh-public-key",
        "pem", "pgp-private-key", "pgp-public-key", "x509-certificate", "certificate-signing-request", "mnemonic-recovery-phrase",
        "vpn-configuration", "street-address", "ocr-text"
    );
    cases!(Decimal / Any, [1.5, "-10.250", "19.90", "0"], ["1e3", ".5", "1.", "abc", true, ["19.90"]];
        "decimal", "floating-point", "currency-amount", "cryptocurrency-amount", "percentage", "interest-rate", "slider",
        "score", "progress", "measurement", "weight", "length", "temperature", "storage-capacity", "bandwidth", "elevation"
    );
    cases!(Integer / Any, [0, -3, i64::MIN, u64::MAX], [1.5, "1", true]; "integer", "rating");
    cases!(Boolean / Any, [true, false], ["true", 0]; "boolean");
    cases!(TriState / Any, [true, false, "unknown", null], ["maybe", 1]; "tri-state");
    cases!(Date / Any, ["2028-02-29", "1999-12-31"], ["2027-02-29", "2027-01-01T00:00:00Z", 20270101];
        "date", "expiration-date", "renewal-date"
    );
    cases!(DateTime / Any,
        ["2027-03-01T13:45:00Z", "2027-03-01T13:45+02:00", "2027-03-01T13:45:00.5-05:30"],
        ["2027-03-01T13:45:00", "2027-03-01", "2027-03-01T13:45+2", "2027-03-01Té+é", 1803908700];
        "date-and-time", "timestamp", "reminder"
    );
    cases!(Time / Any, ["00:00", "23:59:59"], ["24:00", "1:00", "10:00:", "10:00:00:00", 3600]; "time");
    cases!(Month / Any, ["2027-03"], ["2027-13", "2027-3", "2027-03-01", 202703]; "card-expiration", "month-and-year");
    cases!(Duration / Any, [0, 3600, u64::MAX], [-1, 1.5, "1h"]; "duration", "rotation-interval");
    cases!(Binary / Any, ["aGVsbG8="], ["not base64!", "aGVsbG8", 4, [104, 101]]; "binary", "pkcs12-container");
    cases!(List / Any, [["legacy text", {"value": "kept"}], []], ["legacy text", {"value": "kept"}, 7];
        "array", "recovery-code-set", "certificate-chain", "http-headers", "multiple-choice", "checkbox-selection",
        "multiple-choice-cards", "tags", "geographic-path", "geographic-polygon", "geographic-collection", "multiple-files",
        "image-gallery", "repeater", "repeating-section", "content-builder", "table", "checklist", "ordered-list", "unordered-list"
    );
    cases!(Object / Any, [{"value": "kept", "extension": {"custom": true}}], [[{"value": "kept"}], "legacy text", 8];
        "object", "key-value-pairs", "security-question", "passkey", "hardware-security-key", "http-authentication",
        "digital-signature", "asymmetric-key-pair", "network-endpoint", "database-connection", "ssh-connection",
        "proxy-configuration", "dns-record", "http-header", "environment-variable", "environment-variable-set", "address",
        "signature", "photograph", "recurring-cost", "range", "coordinates", "location", "geographic-point", "file", "image",
        "pdf", "document", "audio", "video", "voice-note", "drawing", "screenshot", "document-scan", "digital-certificate-file",
        "configuration-file", "archive", "binary-object", "field-group", "dynamic-object", "dictionary", "variant"
    );
    cases!(Reference / Any, ["contact-1", ["contact-1", "contact-2"]], [5, [""], [1], {"item": "contact-1"}];
        "emergency-contact", "financial-institution", "record-reference", "one-to-one", "many-to-one", "one-to-many",
        "many-to-many", "polymorphic-reference", "self-reference", "parent-child", "credential-reference", "attachment-reference",
        "field-reference"
    );
    // These storage contracts have no invalid nonempty JSON shape at this validation layer.
    cases!(Json / Any, ["{not JSON text}", false, {"value": 3}, [[1, 2], [3, 4]]], []; "tree", "matrix");
    cases!(Computed / Any, ["ignored", 3, {"value": false}], [];
        "countdown", "reverse-relationship", "lookup", "rollup", "formula", "concatenation", "conditional-value", "count", "sum",
        "average", "minimum", "maximum", "age", "days-until-expiry", "password-strength", "password-reuse", "breach-status",
        "credential-age", "security-score", "completion-percentage", "generated-identifier", "generated-url", "generated-qr-code",
        "record-title"
    );
    cases!(Json / Json, ["{\"a\":[1]}", {"a": 1}, false, "null"], ["{a:1}", "[1,]", "true extra"]; "json");
    cases!(Json / Null, [null, "", {}, []], ["null", 0, false, [null]]; "null");
    cases!(Text / BigInteger, ["-123456789012345678901234567890", "0042"], ["1.5", 5, "+42"]; "big-integer");
    cases!(Text / Digits, ["0042", "000"], [42, "12a", "-12", "١٢"]; "pin", "card-verification-code");
    cases!(Text / Uuid, ["123e4567-e89b-12d3-a456-426614174000", "00000000-0000-0000-0000-000000000000"],
        ["123e4567e89b12d3a456426614174000", "123e4567-e89b-12d3-a456-42661417400g", 123]; "uuid");
    cases!(Text / Email, ["a.b+c@example.co.uk", "x@bücher.de"],
        ["a@localhost", "a b@x.com", ".a@x.com", "a@x..com", "x.com", 1]; "email-address", "email-username");
    cases!(Text / Otpauth, ["otpauth://totp/x?secret=AAAA", "otpauth://"], ["https://x", "AAAA", 1]; "otp-provisioning-uri");
    cases!(Text / Url, ["https://example.com/a?b=1", "ssh://host:22"],
        ["example.com", "mailto:a@b.co", "https://exa mple.com", 1]; "url");
    cases!(Text / Uri, ["mailto:a@b.co", "urn:isbn:1"], ["no-scheme", "a b:c", 1]; "uri");
    cases!(Text / Domain, ["example.com", "bücher.de", "xn--bcher-kva.de"],
        ["localhost", "1.2.3.4", "-a.com", "a_b.com", "a.com/x", 1]; "domain");
    cases!(Text / Hostname, ["db-1", "a.b.local", "10.0.0.1", "::1"], ["a b", "-x", "a..b", 1]; "hostname");
    cases!(Text / Ipv4, ["192.168.0.1"], ["256.0.0.1", "1.2.3", "::1", 1]; "ipv4-address");
    cases!(Text / Ipv6, ["::1", "2001:db8::2"], ["1.2.3.4", "2001:::1", 1]; "ipv6-address");
    cases!(Text / Cidr, ["10.0.0.7/8", "2001:db8::/32", "::1/128", "10.0.0.7/0"],
        ["10.0.0.0", "10.0.0.0/33", "::/129", "10.0.0.0/+8", 1]; "cidr-range");
    cases!(Text / Mac, ["aa:bb:cc:00:11:22", "AA-BB-CC-00-11-22", "aabb.cc00.1122"],
        ["aa:bb:cc:00:11", "aa:bb-cc:00:11:22", "gg:bb:cc:00:11:22", 1]; "mac-address");
    cases!(Integer / Port, [1, 65535], [0, -1, 65536, "22"]; "port");
    cases!(Integer / Year, [1, 2027, 9999], [0, 10000, "2027"]; "year");
    cases!(Date / PastDate, ["2027-01-01", "2024-02-29"], ["2027-01-02", "2027-02-29", 20240101]; "birth-date");
    cases!(Object / DateRange,
        [{"start": "2027-01-01", "end": "2027-01-01"}, {"start": "2027-01-01"}, {"start": "", "end": "2027-01-01"}],
        [{"start": "2027-01-02", "end": "2027-01-01"}, {"start": "x"}, {"end": "2027-01-01T00:00:00Z"}, ["2027-01-01"]];
        "date-range"
    );
    cases!(Object / TimeRange,
        [{"start": "23:00", "end": "01:00"}, {"end": "00:00:00"}, {"start": "12:00", "end": null}],
        [{"start": "24:00", "end": "01:00"}, {"end": 3600}, ["23:00", "01:00"]]; "time-range");
    cases!(Text / Timezone, ["UTC", "Europe/Paris", "America/Argentina/Ushuaia", "Etc/GMT+5"],
        ["Paris", "europe/paris", "Europe/", 1]; "timezone");
    cases!(Text / Currency, ["EUR", "ZZZ"], ["eur", "EURO", 1]; "currency");
    cases!(Text / Card, ["4111 1111 1111 1111", "4111-1111-1111-1111", "378282246310005"],
        ["4111111111111112", "411111", "4111x11111111111", "00000000000000000000", 4111111111111111_u64];
        "credit-card-number", "debit-card-number"
    );
    cases!(Text / Iban, ["GB82 WEST 1234 5698 7654 32", "de89370400440532013000"],
        ["GB82 WEST 1234 5698 7654 33", "GB82", "ü282WEST12345698765432", 1]; "iban");
    cases!(Text / Swift, ["DEUTDEFF", "DEUTDEFF500"], ["DEUTDEF", "deutdeff", "DEU1DEFF", 1]; "swift-bic");
    cases!(Text / Color, ["#fff", "#1234", "#A0B1C2D3", "rgb(0, 10, 255)", "hsla(360,50%,50%,0.5)"],
        ["red", "#ff", "rgb(1,2)", "rgb(a,b,c)", 1]; "color");

    assert_eq!(covered, field_types().iter().map(|kind| kind.id).collect());
}

#[test]
fn documented_shape_limits() {
    let check = |kind, value| check_value(&FieldDef::new(kind, kind, kind), &value, 0).is_empty();
    assert!(check("decimal", json!(format!("-{}", "9".repeat(100)))));
    assert!(!check("decimal", json!("9".repeat(101))));
    assert!(check("array", json!(vec![0; MAX_ITEMS])));
    assert!(!check("array", json!(vec![0; MAX_ITEMS + 1])));
    assert!(!check("json", json!("[".repeat(100_000))));
}
