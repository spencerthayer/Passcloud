# Field types

The 267 built-in field types below are defined in [the field type catalog](../crates/passcloud-core/src/field_types.rs). Types describe individual values; [Record types](record-types.md) lists the schemas that put those values together. See [Data model](data-model.md) for how records are stored.

## How to read this catalog

Each entry lists the **label** and **type ID**, followed by its default `Storage`, validation beyond that storage shape, `Interface` → `Display`, and default `Sensitivity`. An autofill role is included only where the type defines one. The code names identify the defaults, not the names of controls or actions on every platform.

A **schema** defines fields; a **record** is one instance of a schema. A **field definition** has its own stable field ID and a type ID, and can set options such as required, repeatable, choice list, default, unit, target schemas, or child fields. For example, Application password has the field ID `password` with the type `application-password`. Changing a field label does not rename its ID or change its stored values. A type does not define the required status of every field that uses it.

A field definition can override storage, editor, and display and raise sensitivity. It cannot lower the type’s minimum sensitivity. An unrecognized type ID falls back to `Text` with `Input`, `Concealed`, `Secret`, and no extra format check. The fallback is not a selectable built-in type.

Contents: [Basic](#basic) · [Credentials](#credentials) · [Cryptography](#cryptography) · [Network](#network) · [Identity](#identity) · [Financial](#financial) · [Time](#time) · [Selection](#selection) · [Geographic](#geographic) · [Files](#files) · [Relationships](#relationships) · [Composite](#composite) · [Calculated](#calculated).

## Storage and validation

- `Text` and `LongText` are JSON strings. Leading zeros in a PIN, card number, or account number are meaningful text, not a numeric value to reformat. `LongText` is intended for multiline input.
- `Integer` is a signed or unsigned 64-bit JSON whole number. `Decimal` accepts a JSON number or a decimal string with up to 100 characters excluding the optional leading minus, with digits on both sides of a decimal point if used. The interactive editor keeps decimal input as text, such as `"19.90"`. `Floating point` shares this storage; the type name does not promise IEEE-specific handling or a particular precision.
- `Boolean` is `true` or `false`; `TriState` also accepts the string `"unknown"`.
- `Date` is `YYYY-MM-DD`, `Time` is `HH:MM` or `HH:MM:SS` in 24-hour time, `DateTime` is a date plus `T` and a time with `Z` or a `±HH:MM` offset, and `Month` is `YYYY-MM`. `Duration` is an unsigned whole count of seconds. The editor accepts forms like `1d 2h` for a duration and stores `93600`.
- `Json` can hold any JSON shape. The `json` field type also checks that text entered as JSON parses; that extra check is not present for `tree` or `matrix`.
- `List` is a JSON array of at most 10,000 entries. `Object` is a JSON object keyed by part name. With declared child fields, list entries must be objects and their declared children are checked. With no declared children, the base shape does not guarantee a particular set of keys or entry types. App-provided editing layouts can still suggest named parts.
- `Binary` is a standard Base64 string. It is not an uploaded file. `Reference` holds vault record links with optional field targets; the validator checks the corresponding record-ID shape, and record validation also checks saved link targets and their schema restrictions. `Computed` values are not persisted as field values.
- A repeatable field usually wraps the type’s value in an outer list. This is separate from a field whose type already has `List` storage. For a multi-target record reference, set the relationship to many instead of repeating the reference value.

“No extra format check” means the validator still checks the storage shape. An empty string, empty list, empty object, or null is considered blank by the core validator. Required rules are applied separately. A definition can add choice, length, numeric bounds, precision, pattern, allowed or denied value, cross-field, file size, and media-type checks where applicable. The validator caps lists and repeated values at 10,000 entries, limits most format-checked text and pattern inputs to 10,000 bytes, and skips fields whose visibility condition is false. It does not verify that a value works in an external service.

## Sensitivity and client behavior

All values stored in the vault are encrypted at rest, including `General`. Sensitivity controls handling after unlocking, not which encryption is applied.

**Result visibility** sets the initial display of a field in the unlocked record detail: Use default, Hide until shown, or Always show. The record's Field visibility menu can override the definition, including for a saved or derived password. It does not change sensitivity or the rules for copy, search, autofill, export, or re-verification.

- `General` and `Private` are not automatically masked or excluded from search by sensitivity alone; `Private` marks personal data. Read the whole row: a display default can still conceal a value.
- `Confidential` is concealed in the interactive record detail. Some scalar strings expose their last four characters in a partial mask; other values receive a full mask. This level alone does not make a field unsearchable.
- `Secret` fields are concealed and excluded from value search. `Restricted` adds master-password re-verification for actions such as revealing and copying in the interactive app. Composite fields are handled with their declared children in mind: a secret child excludes the parent from search and the highest sensitivity is used for re-verification.
- `OperationOnly` is the schema model’s strongest sensitivity, intended for values used without being shown or copied; field copy is disabled. No built-in field type defaults to it.

The interactive clients use the [shared editor](../crates/passcloud-app/src/shape.rs) and [presentation code](../crates/passcloud-app/src/present.rs). The HTML UI and terminal UI paint those controls differently; for example, the terminal can accept typed dates instead of a graphical calendar. The noninteractive CLI `show` renders text or JSON and omits plaintext for concealed fields. A label such as `Markdown`, `Passkey`, `Camera`, `Map`, `Cards`, `Recurrence`, or `KeyImport` does not imply a separate rich editor, hardware integration, or native action. When no specialized control exists, the app may use text, a list or named parts, an attachment picker, or a read-only placeholder.

An autofill role (such as `username`, `email`, or `cc-number`) tells supported autofill flows what a value means. The browser extension can fill matched fields in the current HTTP(S) tab when requested. The standalone web and desktop forms are record editors, and the iPhone app does not fill into Safari or other apps. Filling depends on the page, matching and permission rules, and the supported set of roles. HOTP is skipped by the app’s autofill flow even though the type declares `one-time-code`.

## Basic

Use these types for general values. Choose a domain-specific type below when it provides the right validation, presentation, or sensitivity. For example, store `"0042"` as an identifier (or a `pin` when it is a secret), not as `integer`. The Markdown and code editor intents can be served by a multiline text box; YAML, XML, and CSV are not parsed by their core format rule.

- **Short text** (`short-text`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Long text** (`long-text`): `LongText`; No extra format check; `Textarea` → `Raw`; `General`.
- **Rich text** (`rich-text`): `LongText`; No extra format check; `Markdown` → `Formatted`; `General`. Uses the same long-text and Markdown defaults as `markdown`, not a separate document format.
- **Markdown** (`markdown`): `LongText`; No extra format check; `Markdown` → `Formatted`; `General`.
- **Code** (`code`): `LongText`; No extra format check; `Code` → `CodeBlock`; `General`.
- **Integer** (`integer`): `Integer`; No extra format check; `Number` → `Raw`; `General`.
- **Big integer** (`big-integer`): `Text`; Whole-number text: ASCII digits, optional leading minus; `Number` → `Raw`; `General`. Use for a whole number outside ordinary integer storage or to preserve leading zeros.
- **Decimal** (`decimal`): `Decimal`; No extra format check; `Number` → `Raw`; `General`.
- **Floating point** (`floating-point`): `Decimal`; No extra format check; `Number` → `Raw`; `General`.
- **Boolean** (`boolean`): `Boolean`; No extra format check; `Toggle` → `Boolean`; `General`.
- **Tri-state** (`tri-state`): `TriState`; No extra format check; `Radio` → `Boolean`; `General`. Use when “unknown” is different from “no.”
- **UUID** (`uuid`): `Text`; 36-character UUID spelling (`8-4-4-4-12` hex); no version check; `Input` → `Raw`; `General`.
- **Identifier** (`identifier`): `Text`; No extra format check; `Input` → `Formatted`; `General`.
- **JSON** (`json`): `Json`; If the value is a string, it must parse as JSON; `Json` → `JsonTree`; `General`.
- **YAML** (`yaml`): `LongText`; No extra format check; `Code` → `CodeBlock`; `General`.
- **XML** (`xml`): `LongText`; No extra format check; `Code` → `CodeBlock`; `General`.
- **CSV** (`csv`): `LongText`; No extra format check; `Table` → `CodeBlock`; `General`.
- **Array** (`array`): `List`; No extra format check; `Repeater` → `Raw`; `General`. An array is one field value; a repeated scalar field is a separate modeling choice.
- **Object** (`object`): `Object`; No extra format check; `Repeater` → `Formatted`; `General`. An object can expose child fields with their own types, or be entered as name/value pairs.
- **Key-value pairs** (`key-value-pairs`): `Object`; No extra format check; `KeyValue` → `Formatted`; `General`.
- **Binary** (`binary`): `Binary`; No extra format check; `Textarea` → `Raw`; `General`.
- **Null** (`null`): `Json`; Blank only; rejects nonempty values; `ReadOnly` → `Raw`; `General`. Represents empty, not the four-character string `null`.

## Credentials

Use text credential types to label and protect secrets without normalizing their values. A field named for a token, password, SSO provider, or signature does not contact an issuer, authenticate, verify a signature, or parse a token by itself. The editor uses a question/answer pair for `security-question`. The `recovery-code-set` is a checklist: the app can generate codes and mark entries used locally; a service must issue or accept the actual recovery codes. Unused entries can be strings; marked entries use `{"text":"…","done":true}`.

Some types have a separate generator action in the record editor, including passwords, passphrases, PINs, selected API credential and token fields, UUIDs, and symmetric encryption keys. Generating a value in Passcloud does not register it with a service.

For `Otp` display, the record editor checks new or changed values by trying to construct a recipe. TOTP and HOTP secret fields accept a Base32 secret or a supported `otpauth://` URI. A URI supplies its own recipe; a bare secret reads the record’s `algorithm`, `digits`, `period`, or `counter` fields if applicable. When settings are missing, the defaults are SHA-1, six digits, and 30 seconds for TOTP or counter zero for a bare HOTP secret. The OTP implementation supports SHA-1, SHA-256, SHA-512, six to eight digits, and TOTP periods of 1 to 3,600 seconds. A HOTP URI includes a counter. A format check by itself is not proof a recipe can produce codes.

The interactive app can display and copy a live code rather than the setup secret. Revealing an HOTP code is not use; after a successful copy, the app saves the advanced counter in the neighboring `counter` field for a bare secret where that field exists, or in the setup URI otherwise. The CLI `otp` and whole-field `get` save an advanced HOTP counter for a URI or a bare secret with a `counter` field; unlike the interactive app, they do not convert a bare secret without that field into a URI. CLI advancement occurs before delivery. The [MCP integration](integrations.md#ai-agents-passcloud-mcp) does not give HOTP codes to agents.

`passkey` and `hardware-security-key` have object storage, but the interactive editor preserves existing values with a read-only placeholder. The type is not a passkey provider, registration workflow, hardware-key interface, or biometric unlock support.

- **Username** (`username`): `Text`; No extra format check; `Input` → `Raw`; `General`. Autofill role: `username`.
- **Email username** (`email-username`): `Text`; Nonempty mailbox (up to 64 bytes, with dot and character restrictions) and a dotted domain; no delivery check; `Input` → `Email`; `Private`. Autofill role: `email`.
- **Password** (`password`): `Text`; No extra format check; `Password` → `Concealed`; `Secret`. Autofill role: `current-password`.
- **Passphrase** (`passphrase`): `Text`; No extra format check; `Password` → `Concealed`; `Secret`. Autofill role: `current-password`.
- **PIN** (`pin`): `Text`; ASCII digits only; `Masked` → `Concealed`; `Secret`.
- **Security question** (`security-question`): `Object`; No extra format check; `Masked` → `Concealed`; `Secret`. Autofill role: `security-answer`. The object can hold `question` and `answer`; both are handled under the field’s secret default.
- **Recovery code** (`recovery-code`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **Recovery code set** (`recovery-code-set`): `List`; No extra format check; `Checklist` → `Concealed`; `Secret`.
- **TOTP secret** (`totp-secret`): `Text`; No extra format check; `Otp` → `Otp`; `Secret`. Autofill role: `one-time-code`. For a code whose moving factor is time.
- **HOTP secret** (`hotp-secret`): `Text`; No extra format check; `Otp` → `Otp`; `Secret`. Autofill role: `one-time-code`. For a code whose moving factor is a counter.
- **OTP provisioning URI** (`otp-provisioning-uri`): `Text`; Must start with `otpauth://`; the OTP action checks the recipe separately; `Otp` → `Otp`; `Secret`.
- **Passkey** (`passkey`): `Object`; No extra format check; `Passkey` → `Passkey`; `Restricted`. Existing registration material; the app does not enroll or use it as an authenticator.
- **Hardware security key** (`hardware-security-key`): `Object`; No extra format check; `Passkey` → `Passkey`; `Private`. Existing registration data; not a link to a connected physical key.
- **Application password** (`application-password`): `Text`; No extra format check; `Password` → `Concealed`; `Secret`.
- **API key** (`api-key`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **API secret** (`api-secret`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **Bearer token** (`bearer-token`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **OAuth client ID** (`oauth-client-id`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **OAuth client secret** (`oauth-client-secret`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **OAuth access token** (`oauth-access-token`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **OAuth refresh token** (`oauth-refresh-token`): `Text`; No extra format check; `Masked` → `Concealed`; `Restricted`.
- **JWT** (`jwt`): `LongText`; No extra format check; `Masked` → `Concealed`; `Secret`. The format rule does not decode JWT claims or verify a signature.
- **Session token** (`session-token`): `Text`; No extra format check; `Masked` → `Concealed`; `Restricted`.
- **HTTP authentication** (`http-authentication`): `Object`; No extra format check; `Masked` → `Concealed`; `Secret`. The app offers `scheme`, `username`, and `password` parts.
- **Cookie** (`cookie`): `LongText`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **License key** (`license-key`): `Text`; No extra format check; `Input` → `Concealed`; `Confidential`.
- **Activation code** (`activation-code`): `Text`; No extra format check; `Input` → `Concealed`; `Confidential`.
- **Invitation code** (`invitation-code`): `Text`; No extra format check; `Input` → `Concealed`; `Confidential`.
- **SSO provider** (`sso-provider`): `Text`; No extra format check; `Autocomplete` → `Badge`; `General`.
- **Sign-in method** (`sign-in-method`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Digital signature** (`digital-signature`): `Object`; No extra format check; `ReadOnly` → `Fingerprint`; `Confidential`.

## Cryptography

Use these types to store existing key, certificate, fingerprint, or wallet material. `KeyImport` is an input intent, often a pasteable text control, not a guarantee of generation, verification, keychain import, signing, connection, or wallet operations. The display can summarize parseable X.509 certificates; this is presentation, not validation of trust or a live endpoint. Public keys and fingerprints normally use less restrictive defaults than the matching private key.

- **SSH private key** (`ssh-private-key`): `LongText`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **SSH public key** (`ssh-public-key`): `LongText`; No extra format check; `KeyImport` → `CodeBlock`; `General`.
- **SSH key fingerprint** (`ssh-key-fingerprint`): `Text`; No extra format check; `Input` → `Fingerprint`; `General`.
- **PEM** (`pem`): `LongText`; No extra format check; `KeyImport` → `Concealed`; `Secret`. Generic PEM text is treated as secret; use a public certificate type for a public certificate.
- **PGP private key** (`pgp-private-key`): `LongText`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **PGP public key** (`pgp-public-key`): `LongText`; No extra format check; `KeyImport` → `CodeBlock`; `General`.
- **X.509 certificate** (`x509-certificate`): `LongText`; No extra format check; `KeyImport` → `Certificate`; `General`.
- **Certificate chain** (`certificate-chain`): `List`; No extra format check; `KeyImport` → `Certificate`; `General`. A list of certificate values, not a single certificate or a trust assertion.
- **Certificate signing request** (`certificate-signing-request`): `LongText`; No extra format check; `KeyImport` → `CodeBlock`; `General`.
- **PKCS#12 container** (`pkcs12-container`): `Binary`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **Symmetric encryption key** (`symmetric-encryption-key`): `Text`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **Asymmetric key pair** (`asymmetric-key-pair`): `Object`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **Cryptographic hash** (`cryptographic-hash`): `Text`; No extra format check; `Input` → `Fingerprint`; `General`.
- **Fingerprint** (`fingerprint`): `Text`; No extra format check; `Input` → `Fingerprint`; `General`. A key or artifact fingerprint is identifying text, not a biometric reading.
- **Cryptocurrency private key** (`cryptocurrency-private-key`): `Text`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **Cryptocurrency public key** (`cryptocurrency-public-key`): `Text`; No extra format check; `Input` → `Fingerprint`; `Private`.
- **Wallet address** (`wallet-address`): `Text`; No extra format check; `Input` → `Formatted`; `Private`.
- **Mnemonic recovery phrase** (`mnemonic-recovery-phrase`): `LongText`; No extra format check; `Masked` → `Concealed`; `Restricted`.
- **Extended public key** (`extended-public-key`): `Text`; No extra format check; `Input` → `Fingerprint`; `Confidential`.
- **Extended private key** (`extended-private-key`): `Text`; No extra format check; `KeyImport` → `Concealed`; `Restricted`.
- **Derivation path** (`derivation-path`): `Text`; No extra format check; `Input` → `Raw`; `General`.

## Network

Use network types for endpoints, identifiers, and connection settings, not to make a connection. For example, use `hostname` for `localhost`, `domain` for `example.com`, and `url` for `https://example.com`. A value may pass URL or URI validation without being openable: the interactive app only offers links with `http`, `https`, `mailto`, or `tel` schemes. For `dns-record` the editor offers name, type, value, and TTL; it does not look up or modify DNS. Headers and environment variables are secret by default because they commonly carry credentials.

- **URL** (`url`): `Text`; Full parsed URL with a host, without whitespace or control characters; `Input` → `Link`; `General`.
- **URI** (`uri`): `Text`; Parsed absolute URI, without whitespace or control characters; a host is not required; `Input` → `Link`; `General`.
- **Domain** (`domain`): `Text`; Dotted DNS name with an alphabetic character in its final label; internationalized names are supported; `Input` → `Link`; `General`.
- **Hostname** (`hostname`): `Text`; DNS name, including one-label names, or an IPv4/IPv6 address; `Input` → `Raw`; `General`.
- **IPv4 address** (`ipv4-address`): `Text`; Parses as IPv4; `Input` → `Raw`; `General`.
- **IPv6 address** (`ipv6-address`): `Text`; Parses as IPv6; `Input` → `Raw`; `General`.
- **CIDR range** (`cidr-range`): `Text`; IP address and slash prefix length, `0–32` for IPv4 or `0–128` for IPv6; host bits need not be zero; `Input` → `Raw`; `General`.
- **MAC address** (`mac-address`): `Text`; Hex MAC in `aa:bb:cc:dd:ee:ff`, hyphenated, or `aabb.ccdd.eeff` form; `Input` → `Formatted`; `General`.
- **Port** (`port`): `Integer`; Whole number from 1 to 65,535; `Number` → `Raw`; `General`.
- **Protocol** (`protocol`): `Text`; No extra format check; `Autocomplete` → `Badge`; `General`.
- **Network endpoint** (`network-endpoint`): `Object`; No extra format check; `Repeater` → `Formatted`; `General`. The app offers `host`, `port`, and `protocol` parts.
- **Connection string** (`connection-string`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **Database connection** (`database-connection`): `Object`; No extra format check; `Repeater` → `Concealed`; `Secret`. The app offers `host`, `port`, `database`, `username`, and `password` parts.
- **SSH connection** (`ssh-connection`): `Object`; No extra format check; `Repeater` → `Formatted`; `Confidential`. The app offers `host`, `port`, and `username` parts; the SSH connection record type is a separate schema.
- **VPN configuration** (`vpn-configuration`): `LongText`; No extra format check; `Code` → `Concealed`; `Secret`.
- **Proxy configuration** (`proxy-configuration`): `Object`; No extra format check; `Repeater` → `Formatted`; `Confidential`. The app offers `host`, `port`, `username`, and `password` parts.
- **DNS record** (`dns-record`): `Object`; No extra format check; `Repeater` → `Formatted`; `General`.
- **HTTP header** (`http-header`): `Object`; No extra format check; `KeyValue` → `Concealed`; `Secret`.
- **HTTP headers** (`http-headers`): `List`; No extra format check; `KeyValue` → `Concealed`; `Secret`. A list rather than a map, so a name can appear more than once.
- **Environment variable** (`environment-variable`): `Object`; No extra format check; `KeyValue` → `Concealed`; `Secret`. A named-value object; use explicit rules if only certain names or values are allowed.
- **Environment variable set** (`environment-variable-set`): `Object`; No extra format check; `KeyValue` → `Concealed`; `Secret`. Name/value entries as one object; a shell does not execute the field.
- **File path** (`file-path`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Network share** (`network-share`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Container image** (`container-image`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Git repository** (`git-repository`): `Text`; No extra format check; `Input` → `Link`; `General`. No repository URL format check and no connection to the vault’s sync configuration.
- **Cloud resource identifier** (`cloud-resource-identifier`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Wi-Fi SSID** (`wi-fi-ssid`): `Text`; No extra format check; `Input` → `Raw`; `General`.
- **Wi-Fi authentication** (`wi-fi-authentication`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Wi-Fi credential** (`wi-fi-credential`): `Text`; No extra format check; `Password` → `Concealed`; `Secret`.

## Identity

Use these types for people and personal documents. The address editor offers street, city, region, postal code, and country; it does not verify mail delivery. Telephone, national identifiers, document numbers, and postal codes deliberately use text, with no country-specific format check by default. A signature or photograph field can hold an existing file through the attachment picker; the labels do not provide signing, capture, recognition, or identity verification.

- **Full name** (`full-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Given name** (`given-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`. Autofill role: `given-name`.
- **Middle name** (`middle-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Family name** (`family-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`. Autofill role: `family-name`.
- **Preferred name** (`preferred-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Name prefix** (`name-prefix`): `Text`; No extra format check; `Autocomplete` → `Raw`; `General`.
- **Name suffix** (`name-suffix`): `Text`; No extra format check; `Autocomplete` → `Raw`; `General`.
- **Email address** (`email-address`): `Text`; Nonempty mailbox (up to 64 bytes, with dot and character restrictions) and a dotted domain; no delivery check; `Input` → `Email`; `Private`. Autofill role: `email`.
- **Telephone number** (`telephone-number`): `Text`; No extra format check; `Input` → `Telephone`; `Private`. Autofill role: `tel`.
- **Address** (`address`): `Object`; No extra format check; `Repeater` → `Formatted`; `Private`. Autofill role: `street-address`.
- **Street address** (`street-address`): `LongText`; No extra format check; `Textarea` → `Raw`; `Private`. Autofill role: `street-address`.
- **City** (`city`): `Text`; No extra format check; `Input` → `Raw`; `Private`. Autofill role: `address-level2`.
- **State or province** (`state-or-province`): `Text`; No extra format check; `Autocomplete` → `Raw`; `Private`. Autofill role: `address-level1`.
- **Postal code** (`postal-code`): `Text`; No extra format check; `Input` → `Raw`; `Private`. Autofill role: `postal-code`.
- **Country** (`country`): `Text`; No extra format check; `Autocomplete` → `Raw`; `General`. Autofill role: `country`.
- **Nationality** (`nationality`): `Text`; No extra format check; `Autocomplete` → `Raw`; `Private`.
- **Language** (`language`): `Text`; No extra format check; `Autocomplete` → `Raw`; `General`.
- **Birth date** (`birth-date`): `Date`; Valid date, no later than today; `Calendar` → `Formatted`; `Private`. Autofill role: `bday`.
- **Government identifier** (`government-identifier`): `Text`; No extra format check; `Masked` → `Concealed`; `Confidential`.
- **Social Security number** (`social-security-number`): `Text`; No extra format check; `Masked` → `Concealed`; `Secret`.
- **Tax identifier** (`tax-identifier`): `Text`; No extra format check; `Masked` → `Concealed`; `Confidential`.
- **Passport number** (`passport-number`): `Text`; No extra format check; `Masked` → `Concealed`; `Confidential`.
- **Driver license number** (`driver-license-number`): `Text`; No extra format check; `Masked` → `Concealed`; `Confidential`.
- **Membership number** (`membership-number`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Employee number** (`employee-number`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Signature** (`signature`): `Object`; No extra format check; `Drawing` → `Thumbnail`; `Confidential`.
- **Photograph** (`photograph`): `Object`; No extra format check; `Camera` → `Thumbnail`; `Private`.
- **Emergency contact** (`emergency-contact`): `Reference`; No extra format check; `RecordPicker` → `Related`; `Private`.

## Financial

Use these types for account identifiers, card details, amounts, and rates. A syntactic or checksum check confirms only the entered shape, not an active card, bank account, currency, beneficiary, or transaction. A `currency-amount` stores the number, not a currency/amount pair; use a separate `currency` field or set a unit on the definition. The `recurring-cost` editor offers amount, currency, and interval together. This is information, not a payment or recurring billing action.

- **Currency amount** (`currency-amount`): `Decimal`; No extra format check; `Number` → `Currency`; `General`.
- **Currency** (`currency`): `Text`; Exactly three uppercase ASCII letters; no currency-code lookup; `Dropdown` → `Raw`; `General`.
- **Credit card number** (`credit-card-number`): `Text`; 12–19 ASCII digits and a valid Luhn checksum; spaces and hyphens are ignored for the check; `Masked` → `Concealed`; `Confidential`. Autofill role: `cc-number`.
- **Debit card number** (`debit-card-number`): `Text`; 12–19 ASCII digits and a valid Luhn checksum; spaces and hyphens are ignored for the check; `Masked` → `Concealed`; `Confidential`. Autofill role: `cc-number`.
- **Cardholder name** (`cardholder-name`): `Text`; No extra format check; `Input` → `Raw`; `Private`. Autofill role: `cc-name`.
- **Card verification code** (`card-verification-code`): `Text`; ASCII digits only; `Masked` → `Concealed`; `Restricted`. Autofill role: `cc-csc`. The default format does not impose a card-brand-specific length.
- **Card expiration** (`card-expiration`): `Month`; No extra format check; `Calendar` → `Expiry`; `Private`. Autofill role: `cc-exp`. Uses `YYYY-MM`; expiry presentation uses the end of the month.
- **Card issuer** (`card-issuer`): `Text`; No extra format check; `Autocomplete` → `Raw`; `General`.
- **Bank account number** (`bank-account-number`): `Text`; No extra format check; `Masked` → `Concealed`; `Confidential`.
- **Routing number** (`routing-number`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **IBAN** (`iban`): `Text`; 15–34 ASCII alphanumerics with two initial letters, two check digits, and a valid mod-97 checksum; spaces and case are ignored for the check; `Input` → `Concealed`; `Confidential`.
- **SWIFT/BIC** (`swift-bic`): `Text`; Eight or eleven characters; first six uppercase ASCII letters, remaining uppercase letters or digits; `Input` → `Raw`; `General`.
- **Sort code** (`sort-code`): `Text`; No extra format check; `Input` → `Formatted`; `Private`.
- **Cryptocurrency amount** (`cryptocurrency-amount`): `Decimal`; No extra format check; `Number` → `Raw`; `Private`.
- **Percentage** (`percentage`): `Decimal`; No extra format check; `Number` → `Percentage`; `General`. The app appends `%` to the stored number; enter `25` for a 25% display.
- **Interest rate** (`interest-rate`): `Decimal`; No extra format check; `Number` → `Percentage`; `General`.
- **Recurring cost** (`recurring-cost`): `Object`; No extra format check; `Repeater` → `Currency`; `General`.
- **Financial institution** (`financial-institution`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.

## Time

Use a date for a calendar day and a date and time when an offset matters. `date-range` and `time-range` are objects with `start` and `end`; an endpoint may be left blank. A date end equal to its start is accepted; a time range may run past midnight. Expiry, countdown, and relative date describe presentation or computed output, not a notification schedule. A `recurrence` value does not run a repeating task.

- **Date** (`date`): `Date`; No extra format check; `Calendar` → `Formatted`; `General`.
- **Time** (`time`): `Time`; No extra format check; `TimePicker` → `Formatted`; `General`.
- **Date and time** (`date-and-time`): `DateTime`; No extra format check; `Calendar` → `Formatted`; `General`.
- **Timestamp** (`timestamp`): `DateTime`; No extra format check; `Calendar` → `RelativeDate`; `General`. A zoned date/time string, not an integer epoch value.
- **Month and year** (`month-and-year`): `Month`; No extra format check; `Calendar` → `Formatted`; `General`.
- **Year** (`year`): `Integer`; Whole number from 1 to 9,999; `Number` → `Raw`; `General`.
- **Date range** (`date-range`): `Object`; `start` and `end` parse as dates; when both are present, `end` must be on or after `start`; `RangePicker` → `Formatted`; `General`.
- **Time range** (`time-range`): `Object`; `start` and `end` parse as 24-hour times; overnight order is allowed; `RangePicker` → `Formatted`; `General`.
- **Duration** (`duration`): `Duration`; No extra format check; `Number` → `Formatted`; `General`.
- **Timezone** (`timezone`): `Text`; `UTC` or a slash-delimited IANA-style name such as `Europe/Paris`; spelling is checked, not the zone database; `Autocomplete` → `Raw`; `General`.
- **Recurrence** (`recurrence`): `Text`; No extra format check; `Recurrence` → `Formatted`; `General`.
- **Expiration date** (`expiration-date`): `Date`; No extra format check; `Calendar` → `Expiry`; `General`.
- **Renewal date** (`renewal-date`): `Date`; No extra format check; `Calendar` → `Countdown`; `General`.
- **Rotation interval** (`rotation-interval`): `Duration`; No extra format check; `Number` → `Formatted`; `General`.
- **Reminder** (`reminder`): `DateTime`; No extra format check; `Calendar` → `RelativeDate`; `General`. Stores one date/time; the type alone does not schedule a notification.
- **Countdown** (`countdown`): `Computed`; No extra format check; `ReadOnly` → `Countdown`; `General`.

## Selection

The field definition supplies choices; using `status`, `priority`, or `category` does not install a standard list. With a choice list, the core checks dropdown, radio, checkbox, card, multi-select and hierarchical selection values. Choice lists reject nontext entries. Autocomplete suggests values without enforcing them as choices. In the interactive editor, several choice intents share basic controls; without choices, many-value selectors can fall back to comma-separated text. Slider and rating controls can suggest bounds, but core numeric limits require explicit options or rules. Measurement fields store a number; put units in the field definition rather than assuming, for example, grams or Celsius.

- **Single choice** (`single-choice`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Multiple choice** (`multiple-choice`): `List`; No extra format check; `MultiSelect` → `Tags`; `General`.
- **Radio selection** (`radio-selection`): `Text`; No extra format check; `Radio` → `Badge`; `General`.
- **Checkbox selection** (`checkbox-selection`): `List`; No extra format check; `Checkboxes` → `Tags`; `General`.
- **Hierarchical selection** (`hierarchical-selection`): `Text`; No extra format check; `Tree` → `Formatted`; `General`.
- **Single choice cards** (`single-choice-cards`): `Text`; No extra format check; `Cards` → `Badge`; `General`.
- **Multiple choice cards** (`multiple-choice-cards`): `List`; No extra format check; `Cards` → `Tags`; `General`.
- **Tags** (`tags`): `List`; No extra format check; `Tags` → `Tags`; `General`.
- **Status** (`status`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Priority** (`priority`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Category** (`category`): `Text`; No extra format check; `Autocomplete` → `Badge`; `General`.
- **Slider** (`slider`): `Decimal`; No extra format check; `Slider` → `Gauge`; `General`.
- **Range** (`range`): `Object`; No extra format check; `DualSlider` → `Formatted`; `General`. The editor offers `min` and `max` parts, not a guaranteed dual-slider control or ordering check.
- **Rating** (`rating`): `Integer`; No extra format check; `Slider` → `Rating`; `General`.
- **Score** (`score`): `Decimal`; No extra format check; `Number` → `Gauge`; `General`.
- **Progress** (`progress`): `Decimal`; No extra format check; `Slider` → `Progress`; `General`.
- **Severity** (`severity`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Risk level** (`risk-level`): `Text`; No extra format check; `Dropdown` → `Badge`; `General`.
- **Measurement** (`measurement`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Weight** (`weight`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Length** (`length`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Temperature** (`temperature`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Storage capacity** (`storage-capacity`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Bandwidth** (`bandwidth`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.
- **Color** (`color`): `Text`; Hex CSS color (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`) or comma-separated `rgb()`, `rgba()`, `hsl()`, `hsla()`; components are checked against a common 0–360 range, not full CSS rules; `Color` → `Swatch`; `General`.
- **Icon** (`icon`): `Text`; No extra format check; `Icon` → `Raw`; `General`.
- **Emoji** (`emoji`): `Text`; No extra format check; `Emoji` → `Raw`; `General`.

## Geographic

The editor offers latitude and longitude for point-like values or repeated entries, and a name for `location`. The presenter can list coordinates without a map. These types do not enforce geographic bounds, polygon geometry, Geohash or Plus Code validity, or fetch a location from a map or sensor.

- **Coordinates** (`coordinates`): `Object`; No extra format check; `Map` → `Map`; `Private`.
- **Location** (`location`): `Object`; No extra format check; `Map` → `Map`; `Private`.
- **Geographic point** (`geographic-point`): `Object`; No extra format check; `Map` → `Map`; `Private`.
- **Geographic path** (`geographic-path`): `List`; No extra format check; `Map` → `Map`; `Private`.
- **Geographic polygon** (`geographic-polygon`): `List`; No extra format check; `Map` → `Map`; `Private`.
- **Geographic collection** (`geographic-collection`): `List`; No extra format check; `Map` → `Map`; `Private`.
- **Geohash** (`geohash`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Plus Code** (`plus-code`): `Text`; No extra format check; `Input` → `Raw`; `Private`.
- **Elevation** (`elevation`): `Decimal`; No extra format check; `Number` → `Formatted`; `General`.

## Files

Use `file`-family values for attachments rather than putting the contents in `binary` or in a textual field. An attached file’s record value is metadata (`id`, `series`, `name`, `type`, `size`, `sha3`, `added`); the file bytes are encrypted separately. A multi-file value is a list of those metadata objects. The catalog format does not sniff or require a MIME type from the field name. Add file size and accepted-media rules to a custom definition where needed.

`Upload`, `Camera`, and `Drawing` with object or list storage use the app’s attachment picker, not a capture or drawing workflow. File controls can show a file summary and save a copy; an image preview is available in a client that draws previews, for supported image formats at up to 8 MiB. The core limits attachments to 32 MiB each, with up to 10,000 attachments and 256 MiB in total for attachments referenced by records and their history.

`barcode` and `qr-code` are text, not attached images. The app can render codes from entered values when they fit the renderer; `Camera` on these text types does not provide scanning. `ocr-text` is text you enter or import, not automatic text recognition. An `audio`, `video`, `pdf`, or `voice-note` field does not promise playback, a document viewer, or recording.

- **File** (`file`): `Object`; No extra format check; `Upload` → `Raw`; `General`.
- **Multiple files** (`multiple-files`): `List`; No extra format check; `Upload` → `Gallery`; `General`.
- **Image** (`image`): `Object`; No extra format check; `Upload` → `Thumbnail`; `General`.
- **Image gallery** (`image-gallery`): `List`; No extra format check; `Upload` → `Gallery`; `General`.
- **PDF** (`pdf`): `Object`; No extra format check; `Upload` → `Thumbnail`; `General`.
- **Document** (`document`): `Object`; No extra format check; `Upload` → `Raw`; `General`.
- **Audio** (`audio`): `Object`; No extra format check; `Upload` → `Raw`; `General`.
- **Video** (`video`): `Object`; No extra format check; `Upload` → `Thumbnail`; `General`.
- **Voice note** (`voice-note`): `Object`; No extra format check; `Upload` → `Raw`; `General`.
- **Drawing** (`drawing`): `Object`; No extra format check; `Drawing` → `Thumbnail`; `General`.
- **Screenshot** (`screenshot`): `Object`; No extra format check; `Camera` → `Thumbnail`; `General`.
- **Document scan** (`document-scan`): `Object`; No extra format check; `Camera` → `Thumbnail`; `Private`.
- **OCR text** (`ocr-text`): `LongText`; No extra format check; `Textarea` → `Raw`; `Private`.
- **Barcode** (`barcode`): `Text`; No extra format check; `Camera` → `Barcode`; `General`.
- **QR code** (`qr-code`): `Text`; No extra format check; `Camera` → `QrCode`; `Confidential`.
- **Digital certificate file** (`digital-certificate-file`): `Object`; No extra format check; `Upload` → `Certificate`; `General`.
- **Configuration file** (`configuration-file`): `Object`; No extra format check; `Upload` → `CodeBlock`; `Confidential`. Consider raising sensitivity to `Secret` if the file contains credentials.
- **Archive** (`archive`): `Object`; No extra format check; `Upload` → `Raw`; `General`.
- **Binary object** (`binary-object`): `Object`; No extra format check; `Upload` → `Raw`; `General`. This type means an attached file, not inline Base64 `Binary` storage.

## Relationships

A reference points to records in the same vault, and the data model can also link to a field of a target. The interactive picker selects records. A reference definition can allow one target or many and constrain allowed schemas. Names like `one-to-many` are not independent enforcement of cardinality, inverse fields, or exclusivity across records; use relationship settings. For example, to link a Server to several SSH keys, use a many-reference restricted to schema `ssh-key`. The app can list which records refer to the current one; the `reverse-relationship`, `lookup`, and `rollup` type IDs alone do not install reverse fields or formulas.

- **Record reference** (`record-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **One-to-one** (`one-to-one`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Many-to-one** (`many-to-one`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **One-to-many** (`one-to-many`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Many-to-many** (`many-to-many`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Polymorphic reference** (`polymorphic-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Self-reference** (`self-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Parent-child** (`parent-child`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Credential reference** (`credential-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Attachment reference** (`attachment-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`.
- **Reverse relationship** (`reverse-relationship`): `Computed`; No extra format check; `ReadOnly` → `RelatedCount`; `General`. A computed relationship intent, not a stored reference.
- **Field reference** (`field-reference`): `Reference`; No extra format check; `RecordPicker` → `Related`; `General`. Can describe a link to a field of a record; the interactive record picker selects records.
- **Lookup** (`lookup`): `Computed`; No extra format check; `ReadOnly` → `Related`; `General`. Use a formula such as `lookup(contact.email)` to read a non-secret field on linked records.
- **Rollup** (`rollup`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`. Use a formula such as `sum(items.quantity)` to aggregate values on linked records.

## Composite

Use object types for one group of named parts, list types for several entries, and JSON types for flexible structured data. For example, a `repeater` with declared `host` and `port` children can hold `[{"host":"mail.example.com","port":993}]`, with the port checked according to its child definition. Without declared children, not every list or object intent gets a specialized editor. A checklist supports entries such as `{"text":"Renew certificate","done":false}`; a dictionary can be entered as name/value pairs.

- **Field group** (`field-group`): `Object`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Repeater** (`repeater`): `List`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Repeating section** (`repeating-section`): `List`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Dynamic object** (`dynamic-object`): `Object`; No extra format check; `KeyValue` → `Formatted`; `General`.
- **Dictionary** (`dictionary`): `Object`; No extra format check; `KeyValue` → `Formatted`; `General`.
- **Content builder** (`content-builder`): `List`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Table** (`table`): `List`; No extra format check; `Table` → `Formatted`; `General`. A list whose default app editor accepts JSON input.
- **Checklist** (`checklist`): `List`; No extra format check; `Checklist` → `Formatted`; `General`. Items can have a local done flag.
- **Ordered list** (`ordered-list`): `List`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Unordered list** (`unordered-list`): `List`; No extra format check; `Repeater` → `Formatted`; `General`.
- **Tree** (`tree`): `Json`; No extra format check; `Tree` → `JsonTree`; `General`.
- **Matrix** (`matrix`): `Json`; No extra format check; `Table` → `Formatted`; `General`.
- **Variant** (`variant`): `Object`; No extra format check; `Repeater` → `Formatted`; `General`.

## Calculated

These types are read-only intents for the result of a configured formula; selecting the type ID does not install an expression. For example, `concat({given-name}, " ", {family-name})` builds a name, while `days_until({expiration})` returns the number of days to a date. The [expression language](../crates/passcloud-core/src/formula.rs) is read-only, has no I/O, and cannot read secret fields directly or through a reference. A `breach-status` or `generated-identifier` field by itself does not do a network scan or create a durable ID. Password auditing and record title generation are separate from selecting a calculated field type.

- **Formula** (`formula`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Concatenation** (`concatenation`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Conditional value** (`conditional-value`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Count** (`count`): `Computed`; No extra format check; `ReadOnly` → `Raw`; `General`.
- **Sum** (`sum`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Average** (`average`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Minimum** (`minimum`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Maximum** (`maximum`): `Computed`; No extra format check; `ReadOnly` → `Formatted`; `General`.
- **Age** (`age`): `Computed`; No extra format check; `ReadOnly` → `RelativeDate`; `General`.
- **Days until expiry** (`days-until-expiry`): `Computed`; No extra format check; `ReadOnly` → `Countdown`; `General`.
- **Password strength** (`password-strength`): `Computed`; No extra format check; `ReadOnly` → `Strength`; `General`.
- **Password reuse** (`password-reuse`): `Computed`; No extra format check; `ReadOnly` → `Badge`; `General`.
- **Breach status** (`breach-status`): `Computed`; No extra format check; `ReadOnly` → `Badge`; `General`.
- **Credential age** (`credential-age`): `Computed`; No extra format check; `ReadOnly` → `RelativeDate`; `General`.
- **Security score** (`security-score`): `Computed`; No extra format check; `ReadOnly` → `Gauge`; `General`.
- **Completion percentage** (`completion-percentage`): `Computed`; No extra format check; `ReadOnly` → `Percentage`; `General`.
- **Generated identifier** (`generated-identifier`): `Computed`; No extra format check; `ReadOnly` → `Raw`; `General`.
- **Generated URL** (`generated-url`): `Computed`; No extra format check; `ReadOnly` → `Link`; `General`.
- **Generated QR code** (`generated-qr-code`): `Computed`; No extra format check; `ReadOnly` → `QrCode`; `Secret`. Requires a formula for the underlying value; QR rendering is a separate display step.
- **Record title** (`record-title`): `Computed`; No extra format check; `ReadOnly` → `Raw`; `General`. The field type does not change the title of the record; schema title patterns are separate.
