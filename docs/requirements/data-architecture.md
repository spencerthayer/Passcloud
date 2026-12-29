# Passcloud data architecture

Passcloud combines a local-first credential vault with a schema builder. A record can hold a password, a document, or structured data with links to other records. Use the full vault to define and manage data. Use [quick access](quick-access.md) to retrieve or act on it. The design takes its credential conventions from 1Password, LastPass and Codebook, and its separate storage, editor and display settings from Directus.

**Status:** “Current” means there is a code path in v4, not that the capability is release-ready on every platform. Catalog entries describe defaults, not proof that a named editor, protocol, or security policy is implemented. “Decide” and “Open” identify product choices, not current behavior. The [field reference](../field-types.md) explains the exact formats and client behavior. The [record template reference](../record-types.md) lists every template field, relationship, choice, and conditional rule. [Cryptography](../cryptography.md) and the [threat model](../threat-model.md) define the security boundary.

**Review order:** [Pick field types](#2-complete-field-type-catalog) → [Review template defaults](#4-built-in-record-templates) → [Set field rules](#5-directus-style-schema-builder) → [Review the decisions that block stronger guarantees](#18-open-decisions-and-release-gates).

## 1. Architectural hierarchy

| Entity | Current model | Design decision |
| --- | --- | --- |
| Account, device, membership | Local vaults do not require a Passcloud account. A vault does not have principals, roles, or a device trust registry. | Decide whether a hosted account or shared vault ever needs separate identities. |
| Vault | Independent unlock and encryption boundary with a derivation profile, encrypted items and attachments. | Keep the core usable offline. Do not grant access as a side effect of adding a link. |
| Collection and schema | A collection is a user-defined schema. Built-in templates are schemas with stable IDs and a version. | Decide how to migrate incompatible schema changes. No table per collection. |
| Template | A reusable schema for creating records. Users can copy built-ins to make their own definitions. | Decide whether templates need their own lifecycle apart from schemas. |
| Record | An item with a schema ID, its own stable ID, title, field values, extra field definitions, and organization metadata. | Keep record identity stable when a title, recipe or folder changes. |
| Section | Groups field definitions for editing. It does not own or change the values. | Decide whether layouts need conditional sections or nested groups. |
| Field definition | Stable field ID plus type, optional overrides and rules. A definition belongs to a schema or one record. | Choose how to deprecate, rename, or replace fields without losing values. |
| Field value | `stored` JSON, a `derived` recipe, or a `reference`. A computed field has no persisted value. | Choose the least powerful representation that retains the required precision and disclosure controls. |
| Relationship | One or more same-vault record IDs, optionally with a target field ID. | Decide cardinality, inverse links, and what happens when a target is removed. |
| Attachment | Metadata in the record and separately encrypted file content. | Set media, size, retention, and preview rules independently of the field label. |
| Revision | Prior title and field values, kept in the item. | Decide field-level retention before offering a no-history guarantee. |
| View | Saved query, layout, columns, sort, and group. | Decide which field values can appear in summaries, including while concealed or filtered. |
| Action | A built-in operation on a record or field with surface-specific support. | A definition can guide retrieval, but cannot grant permission to execute arbitrary code. |

## 2. Complete field type catalog

The [catalog source](../../crates/passcloud-core/src/field_types.rs) declares the ID, label, storage shape, editing interface, display, minimum sensitivity, format rule, and optional autofill role. A template field can override the first three behavioral defaults (storage, editor and display) and raise sensitivity. Its required status, choice values and any default value come from the definition, not from the field type.

Read the defaults as **storage · editor → display**. These names identify intended components. Clients can fall back to a simpler editor or display. “Format” names an extra core check; storage checks still run when no format is listed. See [format details](../field-types.md#storage-and-validation) and [sensitivity](#103-sensitivity-and-disclosure).

- Keep identifiers as strings. `"0042"` can be a PIN or account number. It is not the whole number `42`.
- Missing, `null`, blank text, empty objects, and empty lists normally count as blank. Required fields reject blank values. `false`, `0`, and the tri-state value `"unknown"` are valid values, not blank.
- Kept secrets are encrypted but cannot be regenerated after data loss. A derived password uses a self-contained recipe and the vault profile. Changing a label or a saved login does not silently rebind the recipe.
- **Choose per field:** accept a sample value, specify what is required or repeated, choose validation, and decide what may be shown, copied, filled, searched, or exported. Treat a typed component as provisional until those behaviors are implemented on the required clients.
- **Set result visibility:** on a saved record, open **Actions → Field visibility**, or right-click the field or password. Choose **Use default**, **Hide until shown**, or **Always show**. In the collection builder and custom field editor, **Result visibility** sets the field definition's default.

### 2.1 Basic data

Decimals can keep input as text, up to 100 characters excluding a leading minus. This preserves spelling such as `19.90`, but does not imply arbitrary-precision arithmetic in formulas. Signed or unsigned 64-bit whole numbers use `Integer`; larger whole numbers use `big-integer` text.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `short-text` | Short text | `Text` · `Input` → `Raw` | General | Use for short labels and unstructured metadata. Decide whether line breaks, trimming, a maximum length, or uniqueness matter for this field. |
| `long-text` | Long text | `LongText` · `Textarea` → `Raw` | General | Keep multiline plain text. Decide whether to preserve trailing whitespace and whether paragraphs should be searchable or exportable. |
| `rich-text` | Rich text | `LongText` · `Markdown` → `Formatted` | General | Currently shares Markdown defaults. Decide whether it stays an alias or needs a separate, sanitized document format with a round-trip migration. |
| `markdown` | Markdown | `LongText` · `Markdown` → `Formatted` | General | Keep source text. Decide which Markdown features to render and whether previews should exist. Do not load remote images or execute embedded HTML by default. |
| `code` | Code | `LongText` · `Code` → `CodeBlock` | General | Keep exact source, indentation and line breaks. Decide whether to store a language hint and whether copy should include the whole block. Never run the text. |
| `integer` | Integer | `Integer` · `Number` → `Raw` | General | Use for counts or whole quantities, not identifiers. Set units and bounds. Decide whether negative values and increments other than one are valid. |
| `big-integer` | Big integer | `Text` · `Number` → `Raw`; whole-number text | General | Keep digits as text so large numbers and leading zeros survive. Decide whether to compare numerically, preserve padding, or use a plain identifier instead. |
| `decimal` | Decimal | `Decimal` · `Number` → `Raw` | General | Text input can preserve decimal places such as `19.90`. Set scale and rounding explicitly if used for money; reject silent conversion to float. |
| `floating-point` | Floating point | `Decimal` · `Number` → `Raw` | General | Currently shares `Decimal`. Decide whether an approximate number is needed at all. If so, specify scale, exponent support, and how comparisons tolerate rounding. |
| `boolean` | Boolean | `Boolean` · `Toggle` → `Boolean` | General | Use `true` or `false`. Decide whether a new record starts blank or with an explicit default. Treat `false` as filled, not as missing. |
| `tri-state` | Tri-state | `TriState` · `Radio` → `Boolean` | General | Use `true`, `false`, or `"unknown"`. Decide whether an unanswered field should stay blank or default to Unknown. Do not map either to No. |
| `uuid` | UUID | `Text` · `Input` → `Raw`; UUID spelling | General | The format check tests spelling, not version or uniqueness. Decide whether to allow imported identifiers, offer generation, or require a specific UUID version. |
| `identifier` | Identifier | `Text` · `Input` → `Formatted` | General | Keep exact letters, digits and leading zeros. Set any normal form, uniqueness scope, case rules, and masking per issuer rather than globally. |
| `json` | JSON | `Json` · `Json` → `JsonTree`; valid JSON | General | Keep structured JSON, or valid JSON entered as text. Decide on accepted shapes, depth, and whether an optional schema should restrict keys. Never run contents. |
| `yaml` | YAML | `LongText` · `Code` → `CodeBlock` | General | Currently text. Decide whether to preserve comments or add local syntax checks. Disable object construction and automatic external includes if parsing is added. |
| `xml` | XML | `LongText` · `Code` → `CodeBlock` | General | Currently text. Decide whether local well-formedness checks are useful. Disable external entity and network resolution if parsing is added. |
| `csv` | CSV | `LongText` · `Table` → `CodeBlock` | General | Currently text even with `Table` editor metadata. Choose delimiter, header and quoting policy before adding a grid. Warn about formulas in spreadsheet exports. |
| `array` | Array | `List` · `Repeater` → `Raw` | General | Store an ordered list of values. Decide whether to constrain element types, keep duplicates, and preserve order when editing or merging. |
| `object` | Object | `Object` · `Repeater` → `Formatted` | General | A keyed JSON object. Decide whether only declared children are allowed, how to handle unknown keys, and when to conceal the whole value for a secret child. |
| `key-value-pairs` | Key-value pairs | `Object` · `KeyValue` → `Formatted` | General | Current object form has one value per key. Decide case matching and how to handle duplicate names. Use a list of pairs when duplicates carry meaning. |
| `binary` | Binary | `Binary` · `Textarea` → `Raw` | General | For small inline Base64 data. Decide size and permitted encodings. Use an attachment for files or data that could outgrow the editor. |
| `null` | Null | `Json` · `ReadOnly` → `Raw`; blank only | General | Use for explicit absence; it is not the text `null`. The blank-value rules also accept other empty shapes. Decide whether null must be distinct from unset. |

### 2.2 Credentials and authentication

For OTP, the app can read either a supported setup URI or a Base32 seed. A URI carries its own parameters. For a bare seed with no parameters, the defaults are SHA-1, six digits and a 30-second TOTP period or zero HOTP counter. The app also supports SHA-256, SHA-512, six to eight digits, and TOTP periods from 1 to 3,600 seconds. Copy advances the HOTP counter; preview does not. [OTP details](../field-types.md#credentials) explain CLI delivery and counter differences.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `username` | Username | `Text` · `Input` → `Raw`; autofill `username` | General | Store the login as entered. Keep display and autofill casing separate from the normalized login in a derivation recipe. Decide which site or form may receive it. |
| `email-username` | Email username | `Text` · `Input` → `Email`; email spelling; autofill `email` | Private | Use for a login that must look like email, not every username with `@`. Decide how aliases match without rewriting the mailbox or changing passwords. |
| `password` | Password | `Text` · `Password` → `Concealed`; autofill `current-password` | Secret | Choose a kept secret or a supported recipe. Start concealed. Decide whether copy, explicit autofill, rotation and history fit the credential and policy. |
| `passphrase` | Passphrase | `Text` · `Password` → `Concealed`; autofill `current-password` | Secret | Use for a word-based secret. Store exact spacing and separators. Decide generator word count and separator without rewriting an existing secret. |
| `pin` | PIN | `Text` · `Masked` → `Concealed`; ASCII digits | Secret | Keep digits as text, including initial zeros. Set an allowed length per service. Use a different concealed text type if letters or punctuation are valid. |
| `security-question` | Security question | `Object` · `Masked` → `Concealed`; autofill `security-answer` | Secret | The editor offers `question` and `answer` parts under the field's secret policy. Decide whether to show the question separately and how to gate answer autofill. |
| `recovery-code` | Recovery code | `Text` · `Masked` → `Concealed` | Secret | Keep the issuer's exact text and conceal it. Decide whether single-code use state is required and whether copying or successful redemption marks it used. |
| `recovery-code-set` | Recovery code set | `List` · `Checklist` → `Concealed` | Secret | The checklist can mark entries used locally. Decide whether used codes remain masked in history and how concurrent use or a replacement set merges. |
| `totp-secret` | TOTP secret | `Text` · `Otp` → `Otp`; autofill `one-time-code` | Secret | Store the Base32 seed or setup URI, show or copy the current code. Decide whether to offer explicit seed export, and cap clipboard time at the code's remaining life where supported. |
| `hotp-secret` | HOTP secret | `Text` · `Otp` → `Otp`; autofill `one-time-code` | Secret | Store a seed with a counter or a setup URI. Preview does not advance it. Decide the cross-device counter rule before treating it as reliably single-use across devices. |
| `otp-provisioning-uri` | OTP provisioning URI | `Text` · `Otp` → `Otp`; `otpauth://` prefix | Secret | Store as a secret, not as a clickable link. Decide what to preserve on import and whether a record with both a seed and a URI chooses one or rejects ambiguity. |
| `passkey` | Passkey | `Object` · `Passkey` → `Passkey` | Restricted | Stores an object, with no WebAuthn provider. Decide eligible relying-party and user metadata before adding enrollment, use, or supported credential exchange. Never treat CSV export as migration. |
| `hardware-security-key` | Hardware security key | `Object` · `Passkey` → `Passkey` | Private | Record registration metadata. Decide how to identify a physical device and track its registrations. Its authenticator private key must not be asked for or stored. |
| `application-password` | Application password | `Text` · `Password` → `Concealed` | Secret | Separate service-issued password with its own scope and expiry. Decide whether to link the primary account and whether this value should ever fill a browser form. |
| `api-key` | API key | `Text` · `Masked` → `Concealed` | Secret | Keep the exact value concealed. Decide whether the provider supplies it or accepts generation, and which record owns scopes, environment, expiry and rotation. |
| `api-secret` | API secret | `Text` · `Masked` → `Concealed` | Secret | Separate from an API identifier or key. Decide whether tools use it only for an approved operation or expose an explicit reveal/copy action. |
| `bearer-token` | Bearer token | `Text` · `Masked` → `Concealed` | Secret | Anyone with the token can use it. Decide which origin, audience, and process may receive it. Do not send it just because a field is named Token. |
| `oauth-client-id` | OAuth client ID | `Text` · `Input` → `Raw` | General | Public application identifier in most flows. Decide provider, tenant and redirect metadata separately from the client secret. Do not infer authorization from the ID. |
| `oauth-client-secret` | OAuth client secret | `Text` · `Masked` → `Concealed` | Secret | Concealed client credential. Decide whether to limit export, record expiry and allow more than one active version during rotation. |
| `oauth-access-token` | OAuth access token | `Text` · `Masked` → `Concealed` | Secret | Keep the issued token and any known expiry. Decide scopes and destination restrictions. Storing it does not refresh, introspect, or revoke it. |
| `oauth-refresh-token` | OAuth refresh token | `Text` · `Masked` → `Concealed` | Restricted | Long-lived credential; restricted handling is the default. Decide whether raw export or copy is ever needed and whether rotation must discard earlier versions. |
| `jwt` | JWT | `LongText` · `Masked` → `Concealed` | Secret | Opaque text today. Decide whether to add local claim inspection. Decoding is not verification, and the UI must distinguish claimed from verified issuer and expiry. |
| `session-token` | Session token | `Text` · `Masked` → `Concealed` | Restricted | Restricted and temporary. Decide whether it should be synchronizable, exportable or retain history at all. Do not create a browser session implicitly. |
| `http-authentication` | HTTP authentication | `Object` · `Masked` → `Concealed` | Secret | The editor offers `scheme`, `username`, and `password`. Decide allowed schemes and origins, and prefer a credential reference if the value is reused. |
| `cookie` | Cookie | `LongText` · `Masked` → `Concealed` | Secret | Keep exact text today. If structured cookies are added, specify origin, domain, path, expiry and security flags. Do not auto-inject them into a browser. |
| `license-key` | License key | `Text` · `Input` → `Concealed` | Confidential | Preserve provider formatting. Decide whether reveal should be partial, whether copying preserves separators, and whether to track seats or activation elsewhere. |
| `activation-code` | Activation code | `Text` · `Input` → `Concealed` | Confidential | Keep code and product linkage separate. Decide expiry and single-use tracking. Do not claim the activation has happened because the code was copied. |
| `invitation-code` | Invitation code | `Text` · `Input` → `Concealed` | Confidential | Decide if one use, expiry and inviter need to be separate fields. Mask the code if possession grants access; do not follow an embedded invitation automatically. |
| `sso-provider` | SSO provider | `Text` · `Autocomplete` → `Badge` | General | A label or configured choice, not an SSO client. Decide whether providers have a managed list and whether the tenant belongs in a separate field. |
| `sign-in-method` | Sign-in method | `Text` · `Dropdown` → `Badge` | General | Choose a configured label. Decide which controls are visible and required for each method. Keep stored alternatives when switching unless the user deletes them. |
| `digital-signature` | Digital signature | `Object` · `ReadOnly` → `Fingerprint` | Confidential | Current object/read-only intent. Decide signature, algorithm, signer reference and what was signed. Distinguish a stored signature from an actual verified result. |

### 2.3 Cryptographic material

`KeyImport` commonly means text or Base64 input. It does not promise key generation, extraction from a keychain, protocol support, or safe non-exportable storage. SSH CLI/agent use is a separate integration. A certificate summary does not verify trust. Wallet fields hold existing material only.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `ssh-private-key` | SSH private key | `LongText` · `KeyImport` → `Concealed` | Restricted | Usually pasted key text. Authorized desktop CLI/agent use is separate. Decide allowed key formats, optional unlock passphrase location and whether raw export is permitted. |
| `ssh-public-key` | SSH public key | `LongText` · `KeyImport` → `CodeBlock` | General | Keep the public key separate from its private key. Decide whether to parse, validate and copy canonical public-key text while retaining the comment. |
| `ssh-key-fingerprint` | SSH key fingerprint | `Text` · `Input` → `Fingerprint` | General | Currently formatted text, not proof of identity. Decide whether it is derived from the key, which algorithm to label, and how mismatches are surfaced. |
| `pem` | PEM | `LongText` · `KeyImport` → `Concealed` | Secret | Treat generic armored data as secret. Decide which block labels are allowed and whether a checked public certificate should be retyped rather than lowering sensitivity. |
| `pgp-private-key` | PGP private key | `LongText` · `KeyImport` → `Concealed` | Restricted | Kept restricted key text. Decide permitted import formats and whether a future operation may use it without exporting it. No PGP agent from this type alone. |
| `pgp-public-key` | PGP public key | `LongText` · `KeyImport` → `CodeBlock` | General | Public material may be copied as text. Decide how to show key IDs and expiry without implying trust in the owner. |
| `x509-certificate` | X.509 certificate | `LongText` · `KeyImport` → `Certificate` | General | Parseable certificates can show a summary. Decide whether to store PEM, DER attachment, or both. A local summary is not trust or endpoint verification. |
| `certificate-chain` | Certificate chain | `List` · `KeyImport` → `Certificate` | General | Store certificates in an ordered list. Decide whether to require leaf-first order and detect duplicate or missing intermediates. Do not infer trust from order. |
| `certificate-signing-request` | Certificate signing request | `LongText` · `KeyImport` → `CodeBlock` | General | Store a request separately from the issued certificate and private key. Decide whether to parse subject and alternative names, and allow only deliberate export. |
| `pkcs12-container` | PKCS#12 container | `Binary` · `KeyImport` → `Concealed` | Restricted | Inline Base64 bundle, not an automatically imported keychain item. Decide file-vs-inline representation and store its unlock secret separately if needed. |
| `symmetric-encryption-key` | Symmetric encryption key | `Text` · `KeyImport` → `Concealed` | Restricted | Treat as restricted. A generator option is not an algorithm choice. Decide permitted encoding, byte length, purpose and whether raw copy/export is needed. |
| `asymmetric-key-pair` | Asymmetric key pair | `Object` · `KeyImport` → `Concealed` | Restricted | Current object has no universal key layout. Decide whether to model separate linked public and private fields so access policy and rotation can differ. |
| `cryptographic-hash` | Cryptographic hash | `Text` · `Input` → `Fingerprint` | General | Store the digest plus an explicit algorithm when interpretation matters. Decide binary-to-text encoding and case normalization; text alone does not validate it. |
| `fingerprint` | Fingerprint | `Text` · `Input` → `Fingerprint` | General | Store a stable display identifier for a known format. Decide grouping, algorithm label and comparison behavior. A fingerprint by itself is not a trust decision. |
| `cryptocurrency-private-key` | Cryptocurrency private key | `Text` · `KeyImport` → `Concealed` | Restricted | Keep only existing material if needed, restricted. Decide whether to allow export, which networks are supported and whether a wallet tool is intentionally out of scope. |
| `cryptocurrency-public-key` | Cryptocurrency public key | `Text` · `Input` → `Fingerprint` | Private | Do not confuse it with a wallet address. Decide which network and encoding to record and whether privacy rules should restrict indexing. |
| `wallet-address` | Wallet address | `Text` · `Input` → `Formatted` | Private | Store exact text and an explicit network. Decide whether to add local checksum validation and disambiguate the same address spelling on different networks. |
| `mnemonic-recovery-phrase` | Mnemonic recovery phrase | `LongText` · `Masked` → `Concealed` | Restricted | Kept restricted text for an existing phrase only. Do not promise creation or deterministic derivation of BIP-39 seeds. Decide whether copy or export should be allowed. |
| `extended-public-key` | Extended public key | `Text` · `Input` → `Fingerprint` | Confidential | Concealed by default. It may expose many wallet addresses. Decide whether export or search is justified and distinguish network and derivation context. |
| `extended-private-key` | Extended private key | `Text` · `KeyImport` → `Concealed` | Restricted | Restricted text that can unlock a branch of keys. Decide if the vault should accept it and, if so, what reveal/export policy applies. No wallet derivation is implied. |
| `derivation-path` | Derivation path | `Text` · `Input` → `Raw` | General | Currently exact text. Decide supported syntax, network context, and whether to link it to a key or wallet. Storing it does not derive a key. |

### 2.4 Network and infrastructure

Open actions use a scheme allowlist that is narrower than URI syntax validation. Named parts such as host, port, protocol, user, and TLS settings help the editor, but only explicitly declared child definitions get their own field validation.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `url` | URL | `Text` · `Input` → `Link`; absolute URL with host | General | Use HTTP(S) for website links. Decide whether it is an autofill association or only a link. Keep the stored URL separate from matching and recipe normalization. |
| `uri` | URI | `Text` · `Input` → `Link`; URI spelling | General | Can represent other schemes. Decide accepted schemes per field; the open action must still use a safe allowlist. Never interpret it as a command. |
| `domain` | Domain | `Text` · `Input` → `Link`; DNS name with a dot | General | Use for a DNS name, not a full URL. Decide handling of IDNs, aliases and suffix matching. Do not derive autofill permission from a domain label alone. |
| `hostname` | Hostname | `Text` · `Input` → `Raw`; hostname or IP | General | Use for network hosts, including allowed single-label hosts. Decide whether IP literals, terminal aliases and environment-qualified names belong in separate fields. |
| `ipv4-address` | IPv4 address | `Text` · `Input` → `Raw`; IPv4 | General | Validate an address without inferring reachability. Decide whether one record needs several addresses and keep any subnet mask in a CIDR field. |
| `ipv6-address` | IPv6 address | `Text` · `Input` → `Raw`; IPv6 | General | Store the IPv6 address as text. Decide whether a scoped zone ID should be modeled separately. Display compression should not change meaning. |
| `cidr-range` | CIDR range | `Text` · `Input` → `Raw`; address and prefix length | General | Use for an IP prefix with length. Decide whether to reject host bits or normalize to the network address. The prefix length check is not a routing check. |
| `mac-address` | MAC address | `Text` · `Input` → `Formatted`; MAC address | General | Store a hardware address as text. Decide how to format separators and whether interface identity, randomization, or vendor metadata is a separate field. |
| `port` | Port | `Integer` · `Number` → `Raw`; 1 to 65,535 | General | Accept a whole number `1` to `65535`. Leave unset for driver defaults. Decide whether an unset port may be inferred from the selected protocol. |
| `protocol` | Protocol | `Text` · `Autocomplete` → `Badge` | General | Use a service-specific choice list where possible. Decide what defaults and fields follow its value. A stored protocol label never authorizes a connection. |
| `network-endpoint` | Network endpoint | `Object` · `Repeater` → `Formatted` | General | Prefer typed host, port, and protocol parts. Decide whether TLS or SNI is separate and whether selecting an endpoint can ever open it. |
| `connection-string` | Connection string | `Text` · `Masked` → `Concealed` | Secret | May embed a password; keep concealed. Decide whether to store a complete DSN or assemble one from typed fields and a linked credential for an approved call. |
| `database-connection` | Database connection | `Object` · `Repeater` → `Concealed` | Secret | The object can hold several connection parts. Decide which driver fields are required and how transport trust is represented. Save does not connect. |
| `ssh-connection` | SSH connection | `Object` · `Repeater` → `Formatted` | Confidential | Prefer host, user, port, key and jump-host references. Decide which approved command may connect and validate its arguments separately from display. |
| `vpn-configuration` | VPN configuration | `LongText` · `Code` → `Concealed` | Secret | Store text as a secret or keep the actual profile as an attachment. Decide whether export must redact keys. No OS VPN installation from saving it. |
| `proxy-configuration` | Proxy configuration | `Object` · `Repeater` → `Formatted` | Confidential | May include credentials despite the formatted object default. Use a secret child or credential reference. Decide protocol, default port and where credentials may be sent. |
| `dns-record` | DNS record | `Object` · `Repeater` → `Formatted` | General | Model name, type, value and TTL separately. Decide multi-value ordering, units and type-specific validation. Saving it should not update DNS. |
| `http-header` | HTTP header | `Object` · `KeyValue` → `Concealed` | Secret | Conceal a name/value pair by default. Decide allowed names per operation; do not interpolate raw newlines or forward authorization headers to an unapproved origin. |
| `http-headers` | HTTP headers | `List` · `KeyValue` → `Concealed` | Secret | Use a list rather than a map when repeated names matter. Decide when order is preserved and which headers may be overridden or redacted. |
| `environment-variable` | Environment variable | `Object` · `KeyValue` → `Concealed` | Secret | Keep the name separate from the concealed value. Decide variable-name rules, approved processes and whether the value comes from a related record. |
| `environment-variable-set` | Environment variable set | `Object` · `KeyValue` → `Concealed` | Secret | A named map is useful for injection. Decide collision order, strict export escaping and whether any values must stay out of the child's environment. |
| `file-path` | File path | `Text` · `Input` → `Raw` | General | Store OS-specific text. Decide absolute vs relative form and path base. Do not open or expand a path merely because it was imported. |
| `network-share` | Network share | `Text` · `Input` → `Raw` | General | Keep the location, not an embedded password. Decide allowable schemes and target credentials before offering an explicitly approved open action. |
| `container-image` | Container image | `Text` · `Input` → `Raw` | General | Keep registry, image, tag or digest as text. Decide whether reproducibility requires a digest. Saving must not pull or run the image. |
| `git-repository` | Git repository | `Text` · `Input` → `Link` | General | Can represent HTTPS or SSH-style locations. Decide how to keep refs and credentials separate and which schemes can open. A record does not configure vault sync. |
| `cloud-resource-identifier` | Cloud resource identifier | `Text` · `Input` → `Raw` | General | Keep provider, region and account context. Decide provider-specific shape checks if needed; do not treat an ARN or resource ID as a secret or authorization by itself. |
| `wi-fi-ssid` | Wi-Fi SSID | `Text` · `Input` → `Raw` | General | Store case and spaces exactly. Decide how to handle hidden networks or nontext SSIDs; a label of the same spelling is not proof of network identity. |
| `wi-fi-authentication` | Wi-Fi authentication | `Text` · `Dropdown` → `Badge` | General | Use explicit choices, including open networks. Decide method-specific requirements. Enterprise Wi-Fi may need identities and certificates, not just a shared password. |
| `wi-fi-credential` | Wi-Fi credential | `Text` · `Password` → `Concealed` | Secret | Concealed network secret. Decide whether to allow a locally generated Wi-Fi QR only on request. A QR containing the password is a disclosure. |

### 2.5 Personal and identity information

Except for format checks such as email and birth date, most identifiers and names can be entered as text with no country-specific validation. Associating a role with a field does not authorize sharing it.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `full-name` | Full name | `Text` · `Input` → `Raw` | Private | Store the person's preferred full spelling. Decide whether a template needs structured name parts as well; do not split a full name at spaces for autofill. |
| `given-name` | Given name | `Text` · `Input` → `Raw`; autofill `given-name` | Private | Keep exact spelling and diacritics. Leave optional where naming conventions do not provide a given name; do not substitute a title or nickname silently. |
| `middle-name` | Middle name | `Text` · `Input` → `Raw` | Private | Allow blank and more than one name or initial. Decide whether to include it in a derived display name without treating it as required. |
| `family-name` | Family name | `Text` · `Input` → `Raw`; autofill `family-name` | Private | Allow punctuation, multiple parts and missing surnames. Decide display ordering by locale or user preference, not by moving the stored value. |
| `preferred-name` | Preferred name | `Text` · `Input` → `Raw` | Private | Use as a display preference. Decide when to use it in titles vs a separate legal name; avoid using it for forms that require a legal name. |
| `name-prefix` | Name prefix | `Text` · `Autocomplete` → `Raw` | General | Offer titles as suggestions rather than a required global list. Decide whether professional or cultural titles belong to the same field. |
| `name-suffix` | Name suffix | `Text` · `Autocomplete` → `Raw` | General | Keep suffixes such as a generation or degree separate from the surname. Decide whether multiple suffixes are supported and ordered. |
| `email-address` | Email address | `Text` · `Input` → `Email`; email spelling; autofill `email` | Private | Use for correspondence, not necessarily an account login. Decide whether explicit Compose is enough and whether autofill may send the stored address to the current origin. |
| `telephone-number` | Telephone number | `Text` · `Input` → `Telephone`; autofill `tel` | Private | Keep original punctuation, country prefix and leading zeros. Decide whether to save a separate normalized dialing value and extension. Keep Dial an explicit action. |
| `address` | Address | `Object` · `Repeater` → `Formatted`; autofill `street-address` | Private | A structured object for one postal address. Decide when to use a separate related address record, and which parts are required for each country. |
| `street-address` | Street address | `LongText` · `Textarea` → `Raw`; autofill `street-address` | Private | Keep address lines in the user's order. Decide whether to split house number, unit, or second lines for forms without losing the original text. |
| `city` | City | `Text` · `Input` → `Raw`; autofill `address-level2` | Private | Keep local spelling and allow diacritics. Decide whether locality and suburb need separate fields for the target postal systems. |
| `state-or-province` | State or province | `Text` · `Autocomplete` → `Raw`; autofill `address-level1` | Private | Offer country-scoped values or plain text. Decide whether to store a regional code, a label, or both; do not require this field for all countries. |
| `postal-code` | Postal code | `Text` · `Input` → `Raw`; autofill `postal-code` | Private | Always text. Keep leading zeros, spacing and case unless country-specific rules say otherwise. Decide between strict validation and accepting imported text. |
| `country` | Country | `Text` · `Autocomplete` → `Raw`; autofill `country` | General | Explicitly choose ISO code vs label and how autofill maps it. The current type does not validate ISO membership. |
| `nationality` | Nationality | `Text` · `Autocomplete` → `Raw` | Private | Separate from current residence or issuing country. Decide if users may enter several nationalities and how to handle unknown or stateless cases. |
| `language` | Language | `Text` · `Autocomplete` → `Raw` | General | Choose a language tag policy, such as BCP 47, and whether preferences may be multiple and ordered. Current text does not enforce a tag registry. |
| `birth-date` | Birth date | `Date` · `Calendar` → `Formatted`; date not in the future; autofill `bday` | Private | Calendar date and no future dates. Decide whether to allow partial dates when a user does not know or want to store the full date. |
| `government-identifier` | Government identifier | `Text` · `Masked` → `Concealed` | Confidential | Conceal as confidential text. Decide issuer, jurisdiction, whether last-four display is appropriate, and whether copying is necessary. |
| `social-security-number` | Social Security number | `Text` · `Masked` → `Concealed` | Secret | A secret identifier, not a numeric value. Decide jurisdiction-specific checks, whether to preserve punctuation and whether export should be allowed at all. |
| `tax-identifier` | Tax identifier | `Text` · `Masked` → `Concealed` | Confidential | Keep jurisdiction and entity type nearby. Decide format and masking per country; a checksum does not establish tax status. |
| `passport-number` | Passport number | `Text` · `Masked` → `Concealed` | Confidential | Keep text with issuer and expiry elsewhere in the record. Decide whether to mask all digits in history/export and whether multiple passports need separate records. |
| `driver-license-number` | Driver license number | `Text` · `Masked` → `Concealed` | Confidential | Use exact issuer formatting. Decide jurisdiction-specific validation, masking and how to track replacements without overwriting the wrong license. |
| `membership-number` | Membership number | `Text` · `Input` → `Raw` | Private | Use text even for all digits. Decide uniqueness per organization and whether PINs or membership secrets are separate concealed fields. |
| `employee-number` | Employee number | `Text` · `Input` → `Raw` | Private | Use text scoped to an employer. Decide whether it should be searchable or included in titles, and separate employment documents into attachments. |
| `signature` | Signature | `Object` · `Drawing` → `Thumbnail` | Confidential | A file-backed representation in the current editor. Decide between image, vector and a captured mark. Do not confuse a handwritten image with a cryptographic signature. |
| `photograph` | Photograph | `Object` · `Camera` → `Thumbnail` | Private | Use an existing image attachment today. Decide whether to strip location metadata on explicit import and how previews/export should protect the image. |
| `emergency-contact` | Emergency contact | `Reference` · `RecordPicker` → `Related` | Private | Link an identity or contact in the same vault. Decide relationship and order separately. A contact record does not grant emergency vault access. |

### 2.6 Financial data

Concealment and exact text matter more than numeric editing for account identifiers. Currency or percentage formatting does not apply an exchange rate, process a payment or verify a financial institution.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `currency-amount` | Currency amount | `Decimal` · `Number` → `Currency` | General | Store decimal amount and a configured currency unit or separate currency field. Decide currency-specific scale and rounding, and whether negative values are allowed. |
| `currency` | Currency | `Text` · `Dropdown` → `Raw`; three uppercase letters | General | Use uppercase currency codes. Current validation checks code shape, not membership in the currency list. Decide how to handle past or non-ISO units. |
| `credit-card-number` | Credit card number | `Text` · `Masked` → `Concealed`; Luhn and length; autofill `cc-number` | Confidential | Store text and check the checksum. Preserve initial zeros if entered and mask by default. Decide autofill scope and whether full number can be copied. |
| `debit-card-number` | Debit card number | `Text` · `Masked` → `Concealed`; Luhn and length; autofill `cc-number` | Confidential | Shares the card-number shape/check. Set its own form and disclosure policy as needed. Keep bank account links and PIN separate. |
| `cardholder-name` | Cardholder name | `Text` · `Input` → `Raw`; autofill `cc-name` | Private | Use the name as printed, not the identity's platform display name by default. Decide whether to link or snapshot identity metadata. |
| `card-verification-code` | Card verification code | `Text` · `Masked` → `Concealed`; ASCII digits; autofill `cc-csc` | Restricted | Restricted digits. Decide whether to store it at all and, if allowed, limit history, export and copy. Apply network-specific length only when known. |
| `card-expiration` | Card expiration | `Month` · `Calendar` → `Expiry`; autofill `cc-exp` | Private | Store month and year, not an arbitrary day. The expiry display uses month end. Decide what past values mean for historical vs active cards. |
| `card-issuer` | Card issuer | `Text` · `Autocomplete` → `Raw` | General | Use an issuer label or a separate institution link. Decide whether issuer and payment network should be distinct and never infer them solely from the number. |
| `bank-account-number` | Bank account number | `Text` · `Masked` → `Concealed` | Confidential | Concealed text. Decide jurisdiction and account-type validation separately. Preserve leading zeros and distinguish an account number from the routing code. |
| `routing-number` | Routing number | `Text` · `Input` → `Raw` | Private | Keep exact regional digits/text. Decide which country or clearing system supplies the format and checksum. No single length works globally. |
| `iban` | IBAN | `Text` · `Input` → `Concealed`; IBAN checksum and length | Confidential | Checksum validation ignores spaces and case. Decide whether to preserve the user's spacing and add per-country lengths before using the value in a payment workflow. |
| `swift-bic` | SWIFT/BIC | `Text` · `Input` → `Raw`; BIC shape | General | Validates the basic uppercase BIC shape. Decide canonical case on import and whether the optional branch is required. No directory or recipient verification. |
| `sort-code` | Sort code | `Text` · `Input` → `Formatted` | Private | Keep separators and zeros. Decide whether this field is UK/Irish-specific or needs a separate regional routing type. Do not store it as an integer. |
| `cryptocurrency-amount` | Cryptocurrency amount | `Decimal` · `Number` → `Raw` | Private | Keep decimal precision. Decide the asset, denomination and max scale separately. Do not infer fiat conversion or exchange rates. |
| `percentage` | Percentage | `Decimal` · `Number` → `Percentage` | General | Use percentage points, such as `25` for 25%. Add `0..100` bounds only where valid and be explicit about fractions when importing. |
| `interest-rate` | Interest rate | `Decimal` · `Number` → `Percentage` | General | Use the percentage convention. Decide whether the field represents nominal rate, APR or APY, and its compounding period. Some rates can be negative. |
| `recurring-cost` | Recurring cost | `Object` · `Repeater` → `Currency` | General | Use structured amount, currency and billing interval. Decide how trials, variable bills and partial periods are represented. A stored interval does not charge anything. |
| `financial-institution` | Financial institution | `Reference` · `RecordPicker` → `Related` | General | Link a same-vault organization or vendor. Decide allowed schemas and whether branch or account support contact belongs on the institution or account. |

### 2.7 Dates, durations and lifecycle

Use ISO-style dates and months and explicit offsets for date-times. Native editors exist for some values, while terminal users can type them. Typed durations such as `1d 2h` store integer seconds. Date display, reminders and recurrence do not start a scheduler.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `date` | Date | `Date` · `Calendar` → `Formatted` | General | A calendar day without a timezone. Decide how to render it locally and whether time or an offset matters for the associated action. |
| `time` | Time | `Time` · `TimePicker` → `Formatted` | General | Wall-clock time, optionally with seconds. Decide what timezone applies if it later becomes a schedule; do not reinterpret it as a UTC instant. |
| `date-and-time` | Date and time | `DateTime` · `Calendar` → `Formatted` | General | Store an offset-bearing instant. Decide whether a named zone must also be retained for daylight-saving rules or future recurring events. |
| `timestamp` | Timestamp | `DateTime` · `Calendar` → `RelativeDate` | General | Same time shape as date-and-time with relative display intent. Decide whether it is user-editable or audit metadata and when to show the absolute timestamp. |
| `month-and-year` | Month and year | `Month` · `Calendar` → `Formatted` | General | Use `YYYY-MM` where a day is unknown or irrelevant. Decide whether expiry uses the start or end of the month; card expiry has its own behavior. |
| `year` | Year | `Integer` · `Number` → `Raw`; 1 to 9,999 | General | Use a year from 1 to 9,999. Decide whether a narrower business range is needed. Do not substitute January 1 for an unknown date. |
| `date-range` | Date range | `Object` · `RangePicker` → `Formatted`; start/end dates, in order | General | Optional start and end; the end cannot precede the start. Decide if both endpoints are required and whether range boundaries are inclusive. |
| `time-range` | Time range | `Object` · `RangePicker` → `Formatted`; start/end times, can cross midnight | General | Optional endpoints; overnight order is accepted. Decide whether equal endpoints mean zero or 24 hours and how to handle daylight-saving transitions. |
| `duration` | Duration | `Duration` · `Number` → `Formatted` | General | Store unsigned whole seconds. Decide display units and bounds. Use recurrence for calendar months, which do not have a fixed duration. |
| `timezone` | Timezone | `Text` · `Autocomplete` → `Raw`; zone name spelling | General | Shape check only. Decide whether to look up names in a local timezone database and whether to accept aliases or require a canonical zone. |
| `recurrence` | Recurrence | `Text` · `Recurrence` → `Formatted` | General | Text today, not a scheduled task. Decide a restricted recurrence format, timezone, end condition, and behavior for nonexistent local times before scheduling. |
| `expiration-date` | Expiration date | `Date` · `Calendar` → `Expiry` | General | Shows expiry and can feed local findings. Decide boundary/timezone and warnings. It does not revoke a credential or notify outside the app on its own. |
| `renewal-date` | Renewal date | `Date` · `Calendar` → `Countdown` | General | Tracks the next renewal. Decide whether updating it is manual or derived from a schedule. Countdown display does not create a notification. |
| `rotation-interval` | Rotation interval | `Duration` · `Number` → `Formatted` | General | An interval in seconds. Decide what counts as a rotation event and how to handle already-overdue credentials. Do not auto-replace a remote password. |
| `reminder` | Reminder | `DateTime` · `Calendar` → `RelativeDate` | General | Store a timestamp. Before adding notifications, decide permission, which device fires, and whether the lock-screen text can name the record. |
| `countdown` | Countdown | `Computed` · `ReadOnly` → `Countdown` | General | Read-only output. Bind it to an explicit target date or formula; decide units, past-due wording and behavior for missing input. |

### 2.8 Selection, classification and measurement

The app has working single and multiple selection controls. Specialized metadata can still fall back to text or a flat choice list. The default slider ranges are `0..100` for Slider and Progress and `1..5` for Rating. A schema can override those values; the visual control does not convert units or implement a workflow.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `single-choice` | Single choice | `Text` · `Dropdown` → `Badge` | General | Store one value from configured choices. Decide whether empty is permitted and how to handle renaming or removing a choice used by old records. |
| `multiple-choice` | Multiple choice | `List` · `MultiSelect` → `Tags` | General | Store a list of selections. Decide min/max choices, deduplication and whether ordering matters to the app or just the user. |
| `radio-selection` | Radio selection | `Text` · `Radio` → `Badge` | General | Use for a short single-choice list. Decide whether no option is a valid state; do not choose the first option just to satisfy required. |
| `checkbox-selection` | Checkbox selection | `List` · `Checkboxes` → `Tags` | General | Use for independently selectable choices. Decide if selecting None is exclusive and whether an empty list is semantically distinct from unset. |
| `hierarchical-selection` | Hierarchical selection | `Text` · `Tree` → `Formatted` | General | Store text, with tree intent. Decide stable node IDs and what happens when a node is moved, hidden, or deleted from the taxonomy. |
| `single-choice-cards` | Single choice cards | `Text` · `Cards` → `Badge` | General | Same single-choice data as a dropdown. Decide what extra context each card shows. Keep keyboard and list alternatives and do not store the card artwork in the value. |
| `multiple-choice-cards` | Multiple choice cards | `List` · `Cards` → `Tags` | General | Same list data as multiple choice. Decide order and selection limits; card visuals should not alter validation or search. |
| `tags` | Tags | `List` · `Tags` → `Tags` | General | A list-valued field, separate from record tags. Decide case, stable labels, deduplication and whether users may add new values from the editor. |
| `status` | Status | `Text` · `Dropdown` → `Badge` | General | A named choice, not a workflow engine. Decide allowed statuses, names and colors, and whether transitions need validation rather than simple selection. |
| `priority` | Priority | `Text` · `Dropdown` → `Badge` | General | Use an ordered choice list. Decide what happens to existing records if priorities are reordered. Display labels independently of their order. |
| `category` | Category | `Text` · `Autocomplete` → `Badge` | General | Currently text with suggestions. Decide between a controlled choice list and a record reference when categories need their own properties or hierarchy. |
| `slider` | Slider | `Decimal` · `Slider` → `Gauge` | General | Set min, max and step and provide exact entry. Decide what happens to existing off-step values and whether limits should also be validation rules. |
| `range` | Range | `Object` · `DualSlider` → `Formatted` | General | An object, not a distinct numeric primitive. Decide the two keys, units, allowed crossing and minimum span. Specify rules separately from the two-handle UI intent. |
| `rating` | Rating | `Integer` · `Slider` → `Rating` | General | Usually a bounded integer with a symbol display. Decide scale, whether zero is valid, and whether fractional ratings require different storage. |
| `score` | Score | `Decimal` · `Number` → `Gauge` | General | Choose units and bounds explicitly and distinguish a manual score from a calculated one. Define how an out-of-range or missing value is displayed. |
| `progress` | Progress | `Decimal` · `Slider` → `Progress` | General | Decide manual vs computed progress, scale and rounding. Use explicit validation if the value must stay within `0..100`. |
| `severity` | Severity | `Text` · `Dropdown` → `Badge` | General | Use ordered choices with labels that explain impact. Decide whether to map to external scores; do not make color the only severity indicator. |
| `risk-level` | Risk level | `Text` · `Dropdown` → `Badge` | General | Use policy-defined categories. Decide whether manual ratings can override computed findings and how changes in a policy affect earlier records. |
| `measurement` | Measurement | `Decimal` · `Number` → `Formatted` | General | Use a decimal and a configured unit. Decide base unit and conversion/rounding before any cross-unit comparisons; labels alone do not convert values. |
| `weight` | Weight | `Decimal` · `Number` → `Formatted` | General | Set a mass unit such as `kg`. Decide whether conversion is supported and whether negative weight is invalid for this context. |
| `length` | Length | `Decimal` · `Number` → `Formatted` | General | Set a unit and requested precision. Decide how to handle entered values in a different unit, instead of silently interpreting them as the default unit. |
| `temperature` | Temperature | `Decimal` · `Number` → `Formatted` | General | Set the scale. Decide whether numeric conversion is supported, and do not reuse generic min/max limits across Celsius and Fahrenheit. |
| `storage-capacity` | Storage capacity | `Decimal` · `Number` → `Formatted` | General | Distinguish decimal units (`GB`) from binary units (`GiB`). Decide whether to store bytes canonically and which unit to display. |
| `bandwidth` | Bandwidth | `Decimal` · `Number` → `Formatted` | General | Distinguish bits from bytes and rate from a total transfer. Decide canonical unit and rounding for reporting. |
| `color` | Color | `Text` · `Color` → `Swatch`; supported CSS color spelling | General | Stores text and shows a swatch where supported. Decide fixed palette vs arbitrary user colors and normalized syntax; the built-in format check is not a full CSS parser. |
| `icon` | Icon | `Text` · `Icon` → `Raw` | General | Store a stable ID from a local allowlist if a picker is added. Decide how unknown IDs fall back and do not fetch an image URL from user data automatically. |
| `emoji` | Emoji | `Text` · `Emoji` → `Raw` | General | Store Unicode text. Decide whether a field allows sequences, one grapheme, or multiple emoji. Do not truncate pieces of a composed character. |

### 2.9 Geographic data

The app offers coordinate inputs and a location list, not a map service. Do not assume the current type validates geometry or knows local place names.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `coordinates` | Coordinates | `Object` · `Map` → `Map` | Private | The editor takes latitude and longitude. Decide datum, decimal precision and valid numeric bounds. Keep location data local unless the user authorizes a provider. |
| `location` | Location | `Object` · `Map` → `Map` | Private | Keep a label and coordinates. Decide whether a named place, street address and point are separate fields, and what gets displayed in results. |
| `geographic-point` | Geographic point | `Object` · `Map` → `Map` | Private | Use one point. Decide a portable shape, coordinate order and support for altitude before introducing map import or export. |
| `geographic-path` | Geographic path | `List` · `Map` → `Map` | Private | Use ordered points. Decide minimum length, whether duplicates matter, and how paths crossing the date line are rendered. |
| `geographic-polygon` | Geographic polygon | `List` · `Map` → `Map` | Private | Current list does not enforce a valid polygon. Decide ring closure, minimum points, orientation, holes and boundaries before offering geometric queries. |
| `geographic-collection` | Geographic collection | `List` · `Map` → `Map` | Private | Current list does not establish a geometry schema. Decide whether to support mixed shapes, and how each member declares its geometry type. |
| `geohash` | Geohash | `Text` · `Input` → `Raw` | Private | Keep the original text. Decide allowed precision and local syntax checks; a longer code can expose a more precise location. |
| `plus-code` | Plus Code | `Text` · `Input` → `Raw` | Private | Keep the original text. Decide whether short codes need a reference locality and when expansion should require user input rather than a network request. |
| `elevation` | Elevation | `Decimal` · `Number` → `Formatted` | General | Use a decimal with a unit. Decide reference level and precision. Allow below-reference values where valid. |

### 2.10 Files and multimedia

Attachments support explicit pick, save copy, removal, and supported image previews. App previews are limited to supported images up to 8 MiB. Camera, scanner, drawing, OCR, audio recording, PDF viewing and video playback are not implied by the field names.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `file` | File | `Object` · `Upload` → `Raw` | General | One encrypted attachment reference. Decide accepted media, max size and whether replacing it keeps an earlier revision. Do not use inline Base64 for general files. |
| `multiple-files` | Multiple files | `List` · `Upload` → `Gallery` | General | A list of attachments. Decide order, duplicates and count limits per field. Removing an entry should not silently remove another record's reference. |
| `image` | Image | `Object` · `Upload` → `Thumbnail` | General | An attachment with image preview intent. Decide MIME validation, size and whether import preserves or strips metadata. Keep an explicit Save Copy action. |
| `image-gallery` | Image gallery | `List` · `Upload` → `Gallery` | General | Several image attachments. Decide order, captions and whether a primary image is needed. Keep previews lazy and local. |
| `pdf` | PDF | `Object` · `Upload` → `Thumbnail` | General | An uploaded file today. Decide whether to enforce MIME and offer a local viewer. Do not run active content or fetch links from an automatic preview. |
| `document` | Document | `Object` · `Upload` → `Raw` | General | Generic uploaded file. Decide preview vs save-copy based on supported MIME, and which metadata helps identify the document without revealing contents. |
| `audio` | Audio | `Object` · `Upload` → `Raw` | General | Audio-file attachment. Decide supported codecs, playback controls and how to avoid automatic playback or creating a plaintext temporary file. |
| `video` | Video | `Object` · `Upload` → `Thumbnail` | General | Video-file attachment. Decide preview and playback limits. A thumbnail intent does not guarantee decoding video or extracting a thumbnail. |
| `voice-note` | Voice note | `Object` · `Upload` → `Raw` | General | Currently attached audio. Decide whether capture is needed and, if so, when microphone consent, trimming, and metadata deletion happen. |
| `drawing` | Drawing | `Object` · `Drawing` → `Thumbnail` | General | Currently an attachment. Decide pen/canvas input vs imported image and whether to keep vector source or a preview render. Do not introduce a new format without a migration path. |
| `screenshot` | Screenshot | `Object` · `Camera` → `Thumbnail` | General | Currently an attachment, not a capture tool. Decide source and redaction workflow before any new screen-capture permission. Keep captured pixels local. |
| `document-scan` | Document scan | `Object` · `Camera` → `Thumbnail` | Private | Currently an attachment, not a scanner. Decide multi-page order, local cropping/rotation, and whether OCR should be separate and opt-in. |
| `ocr-text` | OCR text | `LongText` · `Textarea` → `Raw` | Private | Stores entered or imported text. Decide whether it is editable, searchable, or regenerated from an attachment. Treat extracted account numbers as confidential. |
| `barcode` | Barcode | `Text` · `Camera` → `Barcode` | General | Text rendered locally as a barcode where supported. Decide allowed symbols and scanner behavior; displaying a barcode discloses its contents. |
| `qr-code` | QR code | `Text` · `Camera` → `QrCode` | Confidential | Stores the underlying text, not a QR image. Decide when to render or scan and never open a link or expose a secret automatically. |
| `digital-certificate-file` | Digital certificate file | `Object` · `Upload` → `Certificate` | General | An attached file separate from a parsed certificate field. Decide if supported formats get local summary metadata and whether to check for embedded private material. |
| `configuration-file` | Configuration file | `Object` · `Upload` → `CodeBlock` | Confidential | May contain secrets. Decide whether to require Secret handling, what text may be previewed, and whether an export should be redacted by default. |
| `archive` | Archive | `Object` · `Upload` → `Raw` | General | Store the file opaque unless explicitly extracted. Decide limits and handling for nested or untrusted archives. A saved archive is not an import instruction. |
| `binary-object` | Binary object | `Object` · `Upload` → `Raw` | General | An attached file, unlike `binary` inline Base64. Decide size/media limits and whether the file should be saved as-is rather than rendered. |

### 2.11 Relationships

The picker selects records. `relation.schemas` constrains allowed target schemas, and `relation.many` selects one vs many. Relationship type names do not enforce inverse cardinality, exclusivity or record permissions by themselves.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `record-reference` | Record reference | `Reference` · `RecordPicker` → `Related` | General | Use a record ID from the same vault. Decide allowed target schemas and single vs multiple selection. Links do not copy or grant access to target values. |
| `one-to-one` | One-to-one | `Reference` · `RecordPicker` → `Related` | General | Use a single target. Decide whether to enforce exclusivity across source records and how to reconcile duplicate claims after sync. The label alone does neither. |
| `many-to-one` | Many-to-one | `Reference` · `RecordPicker` → `Related` | General | Each source can store a single target. Decide whether to display an inverse list and what happens if a target is removed. Do not duplicate the inverse relation as independent data. |
| `one-to-many` | One-to-many | `Reference` · `RecordPicker` → `Related` | General | Use multiple links if the source owns the list. Decide which side is canonical and whether one target may appear under more than one parent. |
| `many-to-many` | Many-to-many | `Reference` · `RecordPicker` → `Related` | General | Use multiple links where needed. Decide ordering and uniqueness. If links need roles or dates, use a separate linking record with its own fields. |
| `polymorphic-reference` | Polymorphic reference | `Reference` · `RecordPicker` → `Related` | General | Allow a defined set of schemas or any record. Decide which actions common targets share. Do not assume every target has the same field IDs. |
| `self-reference` | Self-reference | `Reference` · `RecordPicker` → `Related` | General | Restrict to the same collection if appropriate. Decide if links within cycles are valid. A same-collection link is not automatically a parent. |
| `parent-child` | Parent-child | `Reference` · `RecordPicker` → `Related` | General | Model the parent as one link. Decide cycle prevention, root handling, and delete/move behavior. Arbitrary reference fields do not have folder-tree rules. |
| `credential-reference` | Credential reference | `Reference` · `RecordPicker` → `Related` | General | Share a vault record reference, not its secret value. Decide who can use or materialize it. Rotating the vault value does not rotate the remote credential. |
| `attachment-reference` | Attachment reference | `Reference` · `RecordPicker` → `Related` | General | Current reference points to a record, not raw file bytes. Decide if reusable attachments should point to a specific field or immutable content revision. |
| `reverse-relationship` | Reverse relationship | `Computed` · `ReadOnly` → `RelatedCount` | General | The app can already list referrers. A field with this type has no automatic inverse. Decide whether it should show titles, count, or both and which backlinks are eligible. |
| `field-reference` | Field reference | `Reference` · `RecordPicker` → `Related` | General | The value model can carry a field ID; the picker creates whole-record links. Decide how field-level selection, deletion, and sensitivity propagate to consumers. |
| `lookup` | Lookup | `Computed` · `ReadOnly` → `Related` | General | Use an explicit formula today. Decide handling of missing targets, one vs many values, and the source's visibility policy before showing a result. |
| `rollup` | Rollup | `Computed` · `ReadOnly` → `Formatted` | General | Uses an explicit formula rather than automatic aggregation. Decide aggregation, blank handling and whether related records must be deduplicated. |

### 2.12 Composite and repeatable values

Declare child fields to give a composite repeatable parts, labels and validation. Generic objects and lists often use simple key/value or text controls. Building a new visual editor does not automatically add a new value shape.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `field-group` | Field group | `Object` · `Repeater` → `Formatted` | General | One object with named parts. Decide which child values are required and whether a secret child hides the whole group or needs a separately handled field. |
| `repeater` | Repeater | `List` · `Repeater` → `Formatted` | General | A list of entries with the same part definitions. Decide ordering, item IDs, item limits and whether list edits merge as a whole or per item. |
| `repeating-section` | Repeating section | `List` · `Repeater` → `Formatted` | General | Use a repeater when the values repeat. Decide whether the UI should show collapsible groups and what labels identify each group without revealing secrets. |
| `dynamic-object` | Dynamic object | `Object` · `KeyValue` → `Formatted` | General | Use named values when the shape can change. Decide who can add or rename keys and what to do with extra keys on import or schema change. |
| `dictionary` | Dictionary | `Object` · `KeyValue` → `Formatted` | General | One value per key. Decide key validity, case handling and any default value type. Use a list of pairs if duplicate keys are meaningful. |
| `content-builder` | Content builder | `List` · `Repeater` → `Formatted` | General | List without typed blocks today. Decide block types and stable identities before a mixed-component editor. Unknown blocks must round-trip without running code. |
| `table` | Table | `List` · `Table` → `Formatted` | General | List of row objects when parts define columns. Without parts, enter a JSON array. Decide columns, row keys and empty-table handling. |
| `checklist` | Checklist | `List` · `Checklist` → `Formatted` | General | List of items with completion states. Decide if reorder, timestamps and per-item identities matter. Recovery-code sets need separate concurrency rules. |
| `ordered-list` | Ordered list | `List` · `Repeater` → `Formatted` | General | Preserve order. Decide whether values are simple text or defined parts, and what duplicate values mean when moving or deleting one entry. |
| `unordered-list` | Unordered list | `List` · `Repeater` → `Formatted` | General | List storage still keeps order. Decide whether set semantics should deduplicate, normalize or sort values, instead of silently changing stored order. |
| `tree` | Tree | `Json` · `Tree` → `JsonTree` | General | JSON-shaped with tree intent. Decide stable node IDs, depth, allowed moves and cycle checks before offering a tree editor. |
| `matrix` | Matrix | `Json` · `Table` → `Formatted` | General | JSON-shaped. Decide fixed vs variable dimensions, cell types, and row/column identifiers. Do not assume a table renderer validates its shape. |
| `variant` | Variant | `Object` · `Repeater` → `Formatted` | General | Object without branch enforcement. Decide a discriminator, schemas per branch and whether switching type preserves or clears fields from the old branch. |

### 2.13 Calculated and virtual values

A `Computed` type does not install its own formula. Set an expression explicitly. Outputs are not persisted to the record. Local dashboard figures and record title templates exist as separate features.

| Type ID | Field | Current defaults and format | Minimum sensitivity | Behavior to decide |
| --- | --- | --- | --- | --- |
| `formula` | Formula | `Computed` · `ReadOnly` → `Formatted` | General | Write a restricted expression. Decide missing-value and error display. Require bounded evaluation and prevent results from disclosing protected input. |
| `concatenation` | Concatenation | `Computed` · `ReadOnly` → `Formatted` | General | Use an explicit formula. Decide separator, empty-part handling and whether the source is safe to show together, search, or copy. |
| `conditional-value` | Conditional value | `Computed` · `ReadOnly` → `Formatted` | General | Choose a result without saving it. Specify fallback when no rule matches and how conflicting conditions are ordered. |
| `count` | Count | `Computed` · `ReadOnly` → `Raw` | General | Bind to an explicit list or set of links. Decide whether to count valid values only, duplicates, and any inaccessible or removed targets. |
| `sum` | Sum | `Computed` · `ReadOnly` → `Formatted` | General | Add an explicit set of numeric inputs with matching units. Decide precision, missing-value handling and how to signal inconsistent units. |
| `average` | Average | `Computed` · `ReadOnly` → `Formatted` | General | Define which values contribute and exact rounding. An empty input should produce no result unless a schema names a different default. |
| `minimum` | Minimum | `Computed` · `ReadOnly` → `Formatted` | General | Define the source and units. Decide what to show when all values are blank. Do not use zero as an implicit missing value. |
| `maximum` | Maximum | `Computed` · `ReadOnly` → `Formatted` | General | Use an explicit source. Decide date/number meaning and default on no values; missing should not silently become the largest value. |
| `age` | Age | `Computed` · `ReadOnly` → `RelativeDate` | General | Compute from a date, not a birthday inferred from an identifier. Decide whether to display full years or elapsed time and how leap days are handled. |
| `days-until-expiry` | Days until expiry | `Computed` · `ReadOnly` → `Countdown` | General | Bind to an expiry field. Decide the time basis and whether negative values show days overdue. Missing expiry is not expired. |
| `password-strength` | Password strength | `Computed` · `ReadOnly` → `Strength` | General | The catalog type alone produces no score. Use the local health/strength feature; decide whether to expose only a safe summary, never the secret to a formula. |
| `password-reuse` | Password reuse | `Computed` · `ReadOnly` → `Badge` | General | Local dashboard finding, not an automatic field. Decide whether a computed summary should reveal related account names or only the existence of reuse. |
| `breach-status` | Breach status | `Computed` · `ReadOnly` → `Badge` | General | No breach lookup is built. Define Unknown separately from Not found. Require explicit consent and a privacy design before using any external source. |
| `credential-age` | Credential age | `Computed` · `ReadOnly` → `RelativeDate` | General | Choose creation or last credential change as the source, not the latest title edit. Decide behavior when imports do not have a trustworthy date. |
| `security-score` | Security score | `Computed` · `ReadOnly` → `Gauge` | General | A local dashboard score exists, not an auto-bound field formula. Decide what scope, policy version and missing checks accompany the displayed score. |
| `completion-percentage` | Completion percentage | `Computed` · `ReadOnly` → `Percentage` | General | Choose which currently applicable required fields count. Decide whether hidden or computed fields and empty groups change the denominator. |
| `generated-identifier` | Generated identifier | `Computed` · `ReadOnly` → `Raw` | General | Computed value is not a permanent record ID. Decide when a stable identifier should be generated once and stored instead of recomputed. |
| `generated-url` | Generated URL | `Computed` · `ReadOnly` → `Link` | General | Choose trusted scheme and host. Escape components and do not put secrets in URLs. A displayed URL should not open itself. |
| `generated-qr-code` | Generated QR code | `Computed` · `ReadOnly` → `QrCode` | Secret | Define an allowed source and require explicit reveal/preview for sensitive data. A QR image exposes exactly the same content as text. |
| `record-title` | Record title | `Computed` · `ReadOnly` → `Raw` | General | Use the schema's title template for the actual record title. Decide which private/confidential sources should be excluded even when technically readable. |

## 3. Field interfaces and display components

| Family | Current behavior | Decide before extending |
| --- | --- | --- |
| Text, Markdown, code and structured text | Inputs, multiline text, and formatted blocks. JSON can be checked and displayed as structured text. Rich-text/Markdown editing and syntax-highlighted code are not guaranteed by the label. | Choose whether source or rendered output is canonical. Escape or sanitize previews. Do not load remote content without consent. |
| Numeric, choices and dates | Number inputs, sliders, toggles, labeled choices, date/time/month controls where supported. Some controls become typed input in the terminal. A display can show a rating, progress, gauge, currency, percentage, or expiry. | Confirm units, scale, precision, keyboard/touch support and whether valid ranges should be enforced separately from the control. |
| Credentials | Masked input, explicit reveal or copy, password/code generators, OTP display and large-type views for supported fields. Passkey metadata is not a working authenticator. | Set stricter defaults for credentials that should be operation-only. Decide where re-verification is required. |
| Visual and media | Color swatch, attachment summary, image preview, local QR or barcode rendering, and chart/summary displays where supported. `Camera`, `Drawing`, `Color`, `Icon` and `Map` metadata does not supply those specialized pickers. | Choose preview/capture formats. Require an explicit action before exposing any secret as a code, preview, or file. |
| Relationships and composites | Searchable record picker, linked and referring records, editable lists and named parts. A tree-shaped editor, card grid, mixed block editor or row grid is not guaranteed by a type's name. | Decide stable entry identities, cardinality, ordering, and what to reveal from related values. |
| Computed and virtual | Read-only formula results, schema title formatting, and separate health findings. Date displays do not schedule reminders. | Verify that all summaries preserve source disclosure rules. Add no execution capability to a layout or display component. |

## 4. Built-in record templates

The [template source](../../crates/passcloud-core/src/templates.txt) defines the inventory below. These are schema defaults, not requirements to fill every value. `*` means required by the template. Optional Notes is appended automatically except on Secure note and Custom record. The [record template reference](../record-types.md) gives the actual field IDs, sections, order, choices, repeat flags and targets. Change a collection's schema if the workflow needs different required fields or conditions.

### 4.1 Authentication and access

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Login | `login` | Username, Password, Websites, Sign-in method, SSO provider, One-time password, Passkeys, Recovery codes, Security questions |
| Password | `password` | Password\*, Service, Purpose, Rotation date |
| Passkey | `passkey` | Relying party\*, Credential ID, User handle, Key material, Created |
| Two-factor authentication | `two-factor-authentication` | Account, Issuer, Type, Secret, Secret, Setup URI, Algorithm, Digits, Period (seconds), Counter |
| Security key | `security-key` | Manufacturer, Model, Device identifier, Registration records, PIN, Registered with |
| Recovery credentials | `recovery-credentials` | Account, Account record, Recovery codes, Recovery instructions |
| SSO account | `sso-account` | Provider, Account, Tenant, Login URL, Identity |
| Application password | `application-password` | Application, Account, Credential\*, Account record, Scope, Expiration |
| API credential | `api-credential` | Service\*, Endpoint, API key, API secret, Scopes, Expiration |
| OAuth application | `oauth-application` | Name, Client ID, Client secret, Redirect URIs, Scopes, Token endpoint |
| Access token | `access-token` | Token\*, Issuer, Audience, Scopes, Issued, Expiration |
| Physical access | `physical-access` | Location, Access code, Access instructions, Expiration |
| Digital access pass | `digital-access-pass` | Issuer, Identifier, QR code, Valid from, Valid until |

### 4.2 Infrastructure and software development

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Server | `server` | Hostname\*, IPv4 addresses, IPv6 addresses, Operating system, Environment, SSH keys, SSH connections, Administrator credentials |
| Database | `database` | Engine, Hostname, Port, Database, Username, Password, Shared credential, Connection string, TLS, CA certificate, Server |
| SSH key | `ssh-key` | Comment, Private key, Public key, Fingerprint, Algorithm, Passphrase |
| SSH connection | `ssh-connection` | Host\*, Username, Port, Key, Jump host, Server |
| SSL/TLS certificate | `ssl-tls-certificate` | Certificate, Private key, Passphrase, Chain, Issuer, Domains, Expiration, Installed on |
| GPG/PGP key | `gpg-pgp-key` | Public key, Private key, Passphrase, Fingerprint, Identity, Expiration |
| Cloud account | `cloud-account` | Provider, Account ID, Credentials, Console URL, Associated resources |
| IAM service account | `iam-service-account` | Principal, Key ID, Secret key, Key file, Permissions, Scopes, Expiration, Cloud account |
| VPN | `vpn` | Provider, Endpoint, Profile, Username, Secret, Certificates |
| Wireless network | `wireless-network` | SSID\*, Security protocol, Username, Password, Router |
| Router | `router` | Name, Management URL, Username, Password, IP address, MAC address, Firmware, Networks |
| DNS configuration | `dns-configuration` | Domain\*, Provider, Nameservers, Records, Credentials |
| Domain registration | `domain-registration` | Domain\*, Registrar, Account, Renewal date, Transfer code |
| Hosting account | `hosting-account` | Provider, Project, Account, Credentials, Endpoints |
| Git repository | `git-repository` | Repository URL\*, Account, Deploy keys, Access tokens |
| Container registry | `container-registry` | Registry URL, Account, Credential, Shared credential, Namespace |
| CI/CD configuration | `ci-cd-configuration` | Platform, Project, Credentials, Deployment secrets |
| Environment configuration | `environment-configuration` | Environment, Variables, Key-value pairs, Secret references |
| Software license | `software-license` | Product\*, Version, License key, Seats, Purchaser, Expiration |
| Hardware license | `hardware-license` | Device, Identifier, Activation key, Manufacturer |
| Backup configuration | `backup-configuration` | Destination, Credentials, Encryption key, Retention |
| Encryption key | `encryption-key` | Name, Algorithm, Key, Fingerprint, Usage, Status, Created, Rotation interval, Expiration |
| Webhook | `webhook` | Endpoint\*, Signing secret, Event types, Authentication, Headers |
| Infrastructure asset | `infrastructure-asset` | Manufacturer, Model, Serial number, Location, Related credentials |

### 4.3 Financial and commercial

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Credit card | `credit-card` | Cardholder, Number, Expiration, Verification code, PIN, Issuer |
| Debit card | `debit-card` | Cardholder, Number, Expiration, Verification code, PIN, Account |
| Bank account | `bank-account` | Institution, Account type, Account number, Routing number, Sort code, IBAN, SWIFT/BIC, Online banking |
| Investment account | `investment-account` | Institution, Account number, Beneficiaries, Login |
| Retirement account | `retirement-account` | Provider, Account identifier, Beneficiaries |
| Cryptocurrency wallet | `cryptocurrency-wallet` | Network, Addresses, Private keys, Recovery phrase, Derivation paths, Extended public key, Extended private key |
| Cryptocurrency exchange | `cryptocurrency-exchange` | Exchange, Account, Password, Login, API credentials |
| Insurance policy | `insurance-policy` | Provider, Policy number, Coverage, Premium, Start date, Renewal date, Documents |
| Tax record | `tax-record` | Jurisdiction, Year, Identifier, Documents |
| Invoice | `invoice` | Vendor, Vendor record, Amount, Date, Due date, Reference, Attachments |
| Receipt | `receipt` | Merchant, Purchase date, Amount, Warranty, Attachments |
| Subscription | `subscription` | Provider\*, Cost, Billing interval, Renewal date, Account |
| Gift card | `gift-card` | Merchant, Card number, PIN, Balance, Expiry |
| Reward program | `reward-program` | Program, Membership number, PIN, Points, Login |
| Financial agreement | `financial-agreement` | Parties, Reference, Start date, End date, Amount, Document |

### 4.4 Identity and personal documents

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Identity | `identity` | Prefix, Given name, Middle name, Family name, Suffix, Preferred name, Telephone numbers, Email addresses, Addresses, Birth date, Nationality |
| Contact | `contact` | Name\*, Organization, Email addresses, Telephone numbers, Addresses, Relationship |
| Passport | `passport` | Name, Number, Nationality, Issuer, Birth date, Issued, Expiration, Document image |
| Driver license | `driver-license` | Name, Identifier, Jurisdiction, Country, Class, Issued, Expiration, Document image |
| National identity card | `national-identity-card` | Name, Identifier, Issuing authority, Issued, Expiration, Document image |
| Social Security record | `social-security-record` | Name, Identifier, Document |
| Tax identifier | `tax-identifier` | Name, Identifier, Jurisdiction |
| Birth certificate | `birth-certificate` | Name, Birth date, Registration number, Authority, Document |
| Marriage certificate | `marriage-certificate` | Parties, Date, Jurisdiction, Document |
| Immigration document | `immigration-document` | Document type, Identifier, Country, Issued, Expiration, Attachments |
| Visa | `visa` | Country, Visa type, Identifier, Valid from, Valid until, Conditions, Passport |
| Membership | `membership` | Organization, Member name, Member ID, PIN, Expiration |
| Professional license | `professional-license` | Profession, Issuing authority, License number, Expiration |
| Outdoor license | `outdoor-license` | Jurisdiction, Activity, License number, Restrictions, Quotas, Valid from, Valid until |
| Educational record | `educational-record` | Institution, Qualification, Start date, End date, Documents |
| Employment record | `employment-record` | Employer, Employee number, Contacts, Start date, End date, Documents |
| Emergency contact | `emergency-contact` | Identity, Relationship, Telephone numbers, Email addresses |
| Digital identity | `digital-identity` | Provider, Identifier, Verification documents |

### 4.5 Medical and household

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Medical record | `medical-record` | Provider, Date, Reason, Attachments |
| Health insurance | `health-insurance` | Provider, Policy, Member ID, Group number, Contacts |
| Prescription | `prescription` | Medication\*, Dosage, Provider, Pharmacy, Prescribed, Refill date, Expiration |
| Vaccination record | `vaccination-record` | Vaccine\*, Date, Provider, Certificate |
| Medical device | `medical-device` | Manufacturer, Model, Serial number, Documentation |
| Pet record | `pet-record` | Name\*, Species, Microchip ID, Veterinarian, Medical records, Photograph |
| Property | `property` | Address, Ownership records, Contacts, Access records |
| Vehicle | `vehicle` | Manufacturer, Model, VIN, Registration, Insurance, Documents |
| Appliance | `appliance` | Manufacturer, Model, Serial number, Purchase date, Warranty |
| Warranty | `warranty` | Product, Provider, Coverage, Purchase date, Expiration, Documents |
| Home security | `home-security` | System, Management URL, Username, Password, Codes, Emergency contacts |
| Utility account | `utility-account` | Provider, Account number, Service address, Login |
| Travel reservation | `travel-reservation` | Provider, Booking reference, Dates, Travelers, Documents |
| Safe or lock | `safe-or-lock` | Location, Combination, Instructions |
| Estate planning | `estate-planning` | Document name, Document, Parties, Relevant contacts, Instructions |

### 4.6 General-purpose information

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Secure note | `secure-note` | Title, Content, Attachments |
| Document | `document` | Title, File, Description, Created, Expiration |
| Organization | `organization` | Name\*, Website, Contacts, Related records |
| Project | `project` | Name\*, Status, Start date, End date, Infrastructure |
| Asset | `asset` | Name\*, Category, Serial number, Value, Location |
| Inventory | `inventory` | Item\*, Quantity, Location, Purchase date, Price, Supplier |
| Bookmark | `bookmark` | URL\*, Title, Description, Tags |
| Checklist | `checklist` | Title, Tasks |
| Journal entry | `journal-entry` | Date, Content, Attachments |
| Knowledge entry | `knowledge-entry` | Title, Content, References, Tags |
| Configuration | `configuration` | Name\*, Values, Files |
| Custom record | `custom` | No predefined fields. Add fields to the record. |

### 4.7 Compatibility

| Template | Schema ID | Fields supplied by the template |
| --- | --- | --- |
| Email account | `email-account` | Email address\*, Username, Password, Webmail URL, One-time password, Mail servers |
| Instant messaging account | `instant-messaging-account` | Service, Username, Password, Telephone number, Server, One-time password |
| Standalone address | `standalone-address` | Recipient, Address |
| Form-fill profile | `form-fill-profile` | Profile name, Given name, Middle name, Family name, Email address, Telephone number, Organization, Street address, City, State or province, Postal code, Country, Birth date, Payment card |
| Telephone account | `telephone-account` | Provider, Telephone number, Account number, Account PIN, SIM PIN, PUK, Online account |
| Remote desktop connection | `remote-desktop-connection` | Protocol, Host\*, Port, Windows domain, Username, Password, Gateway, Server |
| Vendor | `vendor` | Name\*, Website, Customer number, Email address, Telephone number, Address, Contacts, Login |

### Template decisions that change real workflows

| Template and field | Current | Decide |
| --- | --- | --- |
| Login: username, password, websites | Separate username and password. Websites is repeatable. A new Login with a website and no entered password can receive a derived password. | Choose whether to require a username, distinguish accounts without websites, and keep website matching separate from recipe identity. |
| Login: sign-in method, SSO provider, passkeys | Only the SSO provider field depends on the sign-in method. Passkeys can represent metadata, not usable enrollments. | Decide whether a non-password method hides the password or keeps optional recovery credentials visible. Do not delete saved alternatives automatically. |
| Login and Recovery credentials: recovery codes and questions | The set is a local checklist. Questions hold a concealed question/answer pair. | Decide how to mark a code used across devices and how to keep the prompt visible without exposing the answer. |
| Two-factor authentication: type, secret, setup URI, algorithm, digits, period, counter | The choice changes which secret and timing fields appear; it does not require them. URI and bare seed can both be present. A supported URI carries its own recipe parameters. | Choose whether to require exactly one source, show effective parameters read-only, and warn if HOTP will be used on more than one device. |
| Server and SSH connection: hostname, port, administrator credential, key, jump host | Server hostname and SSH connection host are required. SSH keys and credentials can be related records. | Choose shareable key links instead of duplicating keys, document port defaults, and treat opening a connection as separate authorization. |
| Database: credential, password, connection string, TLS, CA certificate | Inline values and a related credential can coexist. The CA certificate field is visible for `Verify CA`, not `Verify full`. | Set precedence or make inline and linked credentials exclusive. Decide if both verification modes should require a CA field or use the platform store. |
| Credit and debit card: number, expiry, verification code, PIN | Separate concealed fields, with stronger sensitivity for the verification code. A valid number's checksum is not issuer validation. | Decide whether to store verification code/PIN, require a current expiration for filling, and exclude them from routine export or history. |
| Identity and Form-fill profile: name and address | Identity contains structured and repeatable personal data. Form-fill profile has explicit name and address slots. | Decide whether to reference an identity or keep copies for specific billing/shipping profiles, and which web origins may receive them. |
| Cryptocurrency wallet: recovery phrase, private key, derivation path | The template can hold existing material as kept data. Passcloud does not generate or derive BIP-39 seeds. | Decide whether to include these fields in a vault at all, and what restricted handling is necessary if retained. |
| Email account: mail servers | Repeater with protocol, hostname, port, TLS, username, password and a related credential option. | Decide per-entry required fields and whether inbound and outbound entries are needed. A saved record never proves a connection works. |
| Safe or lock: combination | Uses `pin`: digits only, with leading zeros intact. | Use a concealed text field for locks with letters, directions or punctuation. Decide whether to keep location and opening code in the same vault. |
| Document and Secure note: file, content, attachments | Files are encrypted attachments and note text is stored. | Decide if previews reveal private content, whether notes should be searchable, and how replacement or export should handle history. |

## 5. Directus-style schema builder

The builder edits user collections. A built-in template can be copied before editing. A record can also carry its own fields without changing the collection. See the [schema model](../../crates/passcloud-core/src/schema.rs) and [builder](../../crates/passcloud-app/src/builder.rs) for the exact controls and JSON names.

### 5.1 Field definition properties

| Property | Current | Decide or verify |
| --- | --- | --- |
| `id`, `label`, `help`, `placeholder` | IDs connect values and references. A rename updates the label without replacing the ID. Help and placeholder are separate strings. | Treat a new semantic meaning as a new field ID. Do not recycle an old field ID without checking existing values and links. |
| `type`, `storage`, `interface`, `display` | Type supplies defaults. JSON can override storage, editor and display. The builder exposes a subset, including compatible display overrides. | Choose these independently. Treat a change to value shape as a migration, not as a cosmetic editor setting. |
| `options.choices`, `min`, `max`, `step`, `unit` | Choices are editable for supported controls. Other options are in schema JSON. Numeric bounds apply to supported numeric storage. Step and units also guide the UI. | Set an explicit validation rule if correctness depends on a bound. A step that moves a slider does not enforce multiples. |
| `default` | Literal JSON used by record creation in supported clients. Not a formula and not a backfill for existing or imported records. | Default only values that are safe across a whole collection. Do not put secrets in a schema default: definition exports would carry them. |
| `required`, `requiredWhen` | The editor validates required fields when saving. Blank values normally pass other checks. A conditional required rule applies when its condition is true. | Decide what evidence is required to use the record and what can stay blank. Avoid hidden, implicitly required fields. |
| `unique` | An exact-value check against other live records of the same schema at validation time. Distributed writes can still produce duplicates. | Decide casing, normalization and conflict handling before promising uniqueness across devices. |
| `repeated`, `fields` | Repeated values are a list. `fields` defines typed parts of an object or list element. Multi-target links use `relation.many` instead. | Decide ordering, identity, and bounds. Built-in suggested parts do not all have validation rules. |
| `hidden`, `readOnly`, `deprecated` | These guide editor/reporting behavior. Hidden and read-only are not permission checks on every storage, search or export path. Deprecated values may remain in existing records. | Decide what to do with legacy values, and verify each surface before promising that a field cannot be read or changed. |
| `sensitivity` | A definition can raise its type's minimum, never lower it. Composite fields take children into account for secret classification and re-verification. | Choose levels by consequence, not by their color or label. See [sensitivity and disclosure](#103-sensitivity-and-disclosure). |
| `visibility` | A field definition's starting result visibility. A saved record can override it for a top-level field. The choice travels with the encrypted definition or record. | Opt into Always show only when an unlocked detail view can safely display the value. It does not change formatting, sensitivity, search eligibility, or copy/export policy. |
| `searchable`, `copyable`, `exportable` | Opt-out flags on supported paths. Secrets are excluded from value search. Copy/fill, exports and selected sharing enforce specific flags, but support varies by path and by whole field vs nested part. | Validate each channel separately. Do not treat an application flag as a key boundary or a ban across every client. |
| `autofill` | Uses a declared role or the type default. `off` can disable it. The extension supports selected standard and `custom:name` bindings. | Name the permitted origin and form role separately. Leave autofill off for fields whose role does not fit a real form. |
| `clipboardSeconds`, `history` | Present in schema JSON, but they do **not** set per-field retention today. The app uses a common clipboard timeout and whole-record revisions. | Decide enforcement, sync semantics and what existing history is allowed to retain before exposing either as a protection switch. |
| `checks`, `visibleWhen`, `requiredWhen` | Declarative validations and conditions. The builder offers common condition forms. Schema JSON can represent more. | Keep conditions local and deterministic. Visibility never grants permission or deletes a value. |
| `section`, array order | Sections and order group fields. They do not change IDs or access policy. | Keep the edit order clear without relying on a particular screen width. |
| `relation`, `formula` | Relation specifies allowed schema IDs and single or many. Formulas are read-only, bounded and use field IDs. | Set failure behavior for missing targets and arithmetic. Decide which results can safely expose confidential data. |
| Schema `version` and extra JSON | Versions describe changes to the definition. Records do not pin a schema version. Unknown definition keys can round-trip. | A type change is not an automatic migration. Decide how to preserve old values and custom rules before changing types or removing fields. |

Not separate field properties today: nullability independent of required, occurrence limits, default expressions, per-field generator/action configuration, filter/sort permissions, domain-specific expiry policies, icon/color/layout widths, per-field schema versions, or a migration script. Sections exist today. Nested fieldsets, tabs, accordions, notices, custom action panels and conditional sections remain layout proposals.

### 5.2 Example workflow

For a manually assigned server risk, use `integer` storage, a `slider` editor, and a `rating` display. Add a `1..5` range on the definition, not just a visual slider. Decide whether the rating is required and whether a missing value differs from the lowest score. The [schema example](#9-example-schema-and-record) shows the JSON. Use the same process for a currency amount: choose decimal storage, units, input precision, display, and whether the value is needed to save a record.

### 5.3 Validation

| Rule | Current behavior | Decision examples |
| --- | --- | --- |
| Type and format | Checks storage shape and supported semantic formats. Format names do not verify a website, provider, issuer or identity. | Card checksum vs real card validity. IPv4 spelling vs server reachability. |
| Length, numeric bounds and precision | `minLength`, `maxLength`, `min`, `max`, `precision`, with optional options bounds for applicable storage. | Set explicit lengths for PINs and an appropriate scale for funding amounts. |
| Pattern, allowed/denied choices | Bounded regex pattern and value lists (`pattern`, `oneOf`, `noneOf`). Choice enforcement depends on the interface. | Reject placeholder values where sensible. Decide whether issuer-specific license formats are known. |
| Comparisons | `after`, `before` and `equals` compare with another field. `visibleWhen` and `requiredWhen` accept declarative predicates. | Expiry after issuance, or require a certificate when a particular TLS mode is chosen. Test what happens if the compared field is blank. |
| Relationships and attachments | Checks reference shape and valid targets on record validation. File definitions can specify `maxSize` and `accept`; limits also apply at the storage layer. | Require a target schema, restrict accepted image/PDF types, or choose explicit behavior for a missing attachment. |
| Advanced validation | No general JSON Schema engine, arbitrary expressions, standalone cardinality validation, or cross-device uniqueness guarantee. | Decide whether existing checks suffice before adding an engine. |

### 5.4 Conditions and computed fields

Conditions compare with another field by ID. They can test equality, membership, blank/filled state, numeric comparisons, or combinations. A field hidden by a condition is skipped during core validation, but its saved value is **not** cleared. A conditional required rule does not automatically turn on a field. For password vs SSH authentication, test both branches, a switch back to an earlier choice, and importing older values. A conditional field is not a separate security boundary.

The [formula language](../../crates/passcloud-core/src/formula.rs) has no I/O, loops, or user code. It provides arithmetic, conditionals, text, dates, related-record counts and aggregates. A missing value normally yields null; `count` and `sum` of no values are zero, while `avg` is null. It cannot read Secret or stronger input, directly or through a relation. Private and confidential values can still be formula inputs. A display should not make a confidential value public merely because the formula can read it.

## 6. Record organization and views

| Concept | Current behavior | Open decision |
| --- | --- | --- |
| Folder | Hierarchy inside a vault. The UI accepts slash-separated paths such as `Work/Infrastructure`; the vault represents them as folder items with parent IDs. | When moving or renaming a folder, preserve descendant links and decide how duplicate names and conflicting edits should surface. |
| Tags, favorites and pins | Tags classify across folder boundaries. Favorite marks one record for reuse; pin keeps it at the top where supported. Tags on a record are separate from tag-valued fields. | Decide if views need their own pins and tag vocabularies. |
| Archive, trash, permanent deletion | Archive hides inactive records from routine use. Trash is recoverable. Permanent deletion erases current contents and history in the live vault and leaves a tombstone. | Explain that older backups, device copies and Git history can retain the contents. |
| Saved view | A stored query and layout, with columns, sort and group. This is the equivalent of a smart folder. | Decide whether views need custom layout templates or multiple vaults. No workspace object today. |

List, table, gallery, board, calendar, tree, timeline, relationship graph and coordinate-style map views exist. Their scope differs: the map view lists locations rather than fetching tiles, boards need suitable choice fields, and calendars use supported lifecycle dates. The health dashboard is separate from saved views. Search and layout use local unlocked data.

## 7. Field actions and integrations

| Action family | Current behavior | Open or constrained |
| --- | --- | --- |
| Copy, reveal, large type, show a code | Actions in the shared app for supported fields. Concealed and restricted values have separate handling. The display can provide a current OTP instead of its setup secret. | Verify limits for each surface and nested part. Keep QR reveal and clipboard output explicit. |
| Generate, regenerate, restore | Generate candidate values for supported types and restore retained revisions. Site recipes can produce a new version. | Generating a local replacement does not change a remote login. Keep external rotation, confirmation and version history separate. |
| Open, compose, dial, preview | Safe link actions for supported schemes and local attachment previews where available. | Do not auto-open paths, applications, embedded links or imported code. |
| Autofill and auto-type | Browser autofill works on supported fields. Action sequences can be stored and inspected via CLI. | The app does not execute sequences or inject keystrokes into other apps. |
| Connect, authenticate, inject | Explicit CLI connection and process actions and a local SSH agent support specific workflows. [MCP grants](../integrations.md#ai-agents-passcloud-mcp) limit an agent to approved operations. | Passkey authentication, arbitrary signing and signature verification as field actions, and blanket access to vault secrets are not implemented. |
| Share, export, reminders | Selected-field shares, approved exports, and lifecycle dates. | Provider-side rotation, automatic reminders and calling arbitrary code from templates are not built. |

Set defaults at the supported record or collection level. Per-field and per-context default actions are product decisions. Creating, duplicating, or linking a record must not give an external client permission to operate on its secrets. See [quick access](quick-access.md) and [integrations](../integrations.md).

## 8. Physical storage

Passcloud uses a fixed set of encrypted item formats, not SQLCipher, dynamic SQL tables, or a separate table for each type. JSON values sit inside authenticated encrypted documents. The same logical model runs on folder storage and the browser's local store.

| Object | Current representation | Consequence |
| --- | --- | --- |
| Vault header | `vault.json` contains the public derivation profile and the wrapped vault data key. | It is needed to open, recover or derive for the same profile. Never describe a profile alone as a backup of all records. |
| Records, custom schemas, folders, views and preferences | `items/<id>.pc` holds encrypted items. Each record holds its own field values and organization attributes. | Server-side search cannot read these values. An unlocked client does search and validation. |
| Links, tags and record attributes | IDs and values inside encrypted items, rather than separate plaintext join tables. | A sync provider can see file information such as counts and timing, not plaintext titles and values. |
| Attachments | `attachments/` holds separately encrypted chunks. File names, MIME types, content revision and other metadata are in the record value. Current limits: 32 MiB per file, 256 MiB and 10,000 attachments including retained history. | A file can be referenced before its bytes arrive. Removing a field does not remove bytes still needed by history. |
| History and tombstones | Up to 20 prior title/field snapshots, plus markers for permanent deletion. | Tags, folder and favorite are not restored by ordinary retained field history. Git and historic backups are separate copies. |
| Settings | One encrypted item merges settings by individual choice. It includes normalization options, lock settings, health policy/exception choices and theme/variant. | Palette and mode sync independently and apply after unlock. Local device credentials and grants are not shared vault settings. |

Accounts, devices, wrapped recipient keys, role membership, sync cursors, audit events, reminders and emergency grants have no physical tables today. Add logical entities only when a supported workflow needs them. See [Data model](../data-model.md) and [Sync](../sync.md).

## 9. Example schema and record

This schema definition uses current v4 property names. It is a custom lab server, not an override of the built-in `server` template. It contains no record values or secrets. The schema import limits are 256 KiB, 500 fields including parts, and four levels of field nesting. Its ID, name, field IDs and type names have bounded lengths. Sharing a definition does not automatically share records, but any literal listed in a definition can appear in plaintext schema JSON.

```json
{
  "id": "lab-server",
  "name": "Lab server",
  "version": 1,
  "title": "{hostname}",
  "sections": [{"id": "access", "label": "Access"}],
  "fields": [
    {"id": "hostname", "label": "Hostname", "type": "hostname", "required": true},
    {"id": "environment", "label": "Environment", "type": "single-choice", "options": {"choices": ["Development", "Staging", "Production"]}},
    {"id": "port", "label": "Port", "type": "port", "default": 22, "section": "access"},
    {"id": "method", "label": "Authentication", "type": "radio-selection", "section": "access", "required": true,
      "options": {"choices": ["Password", "SSH key"]}},
    {"id": "password", "label": "Password", "type": "password", "sensitivity": "restricted", "section": "access",
      "visibleWhen": {"op": "equals", "field": "method", "value": "Password"},
      "requiredWhen": {"op": "equals", "field": "method", "value": "Password"}},
    {"id": "key", "label": "SSH key", "type": "record-reference", "section": "access",
      "relation": {"schemas": ["ssh-key"], "many": false},
      "visibleWhen": {"op": "equals", "field": "method", "value": "SSH key"},
      "requiredWhen": {"op": "equals", "field": "method", "value": "SSH key"}},
    {"id": "risk", "label": "Risk", "type": "integer", "interface": "slider", "display": "rating",
      "options": {"min": 1, "max": 5, "step": 1}}
  ]
}
```

A fictional decrypted item. It assumes the SSH key ID already exists in the same vault. This is an item shape for illustration, not a plaintext storage or backup format.

```json
{
  "id": "aaaaaaaaaaaaaaaaaaaaaaaaaa",
  "schema": "lab-server",
  "title": "lab-01.example.com",
  "tags": ["staging"],
  "created": "1798761600000:0:1",
  "updated": "1798761600000:0:1",
  "fields": [
    {"id": "hostname", "value": {"mode": "stored", "value": "lab-01.example.com"}},
    {"id": "environment", "value": {"mode": "stored", "value": "Staging"}},
    {"id": "port", "value": {"mode": "stored", "value": 22}},
    {"id": "method", "value": {"mode": "stored", "value": "SSH key"}},
    {"id": "key", "value": {"mode": "reference", "to": [{"item": "baaaaaaaaaaaaaaaaaaaaaaaaa"}]}},
    {"id": "risk", "value": {"mode": "stored", "value": 4}}
  ]
}
```

## 10. Encryption and security architecture

### 10.1 Keys and recovery

The vault and password derivation use separate key material. The master password and immutable profile drive generation. A distinct key protects the wrapped random vault data key. High Security also requires a recovery secret. Where supported, the device's secret store can keep it unless the user opts to type it each time. No recovery secret belongs in a backup, exported profile, record, or plaintext note. An exported profile is enough to restore generation inputs, not stored secrets, attachments, or all history. See [Recovery and migration](../crypto-migration.md).

### 10.2 Storage and device controls

| Control | Current behavior and limit |
| --- | --- |
| Encryption and integrity | Argon2id for unlocking, KMAC-based derivation, AES-256-GCM for encrypted writes. See [the normative specification](../cryptography.md) for suites, versioning, and exact parameters. An independent review and device measurements remain release work. |
| Session locking | Idle locking defaults to 15 minutes. macOS can lock on device lock or sleep separately. Target mobile/native provider and biometric workflows are separate, not implied by the lock control. |
| Clipboard | Copy has a common timeout, shortened for expiring codes where supported. Clipboard clearing and history exclusion depend on the OS/client. Per-field `clipboardSeconds` does not control it today. |
| Local memory and logs | Keep plaintext local and short-lived. Native secret buffers have best-effort cleanup; browser input and string copies do not have the same guarantees. Never deliberately log decrypted values. |
| Rollback and tampering | Invalid ciphertext is rejected. A device with a mirror of a newer state can handle older copies. A fresh clone with no checkpoint cannot establish freshness. See [sync limits](../sync.md#what-this-does-not-protect-against). |
| Mobile, updates and revocation | Do not claim biometric unlock, generalized screenshot prevention, signed public releases, or revocable per-device grants. Shared passwords and previously opened copies cannot be taken back remotely. |

### 10.3 Sensitivity and disclosure

All levels are encrypted at rest. Classification affects handling **after unlock**. Unknown field types fall back to concealed secret text. A level is not an independent key or a guarantee that an authorized user cannot reproduce data.

**Always show is opt-in for the active, unlocked record detail.** It can display saved or derived passwords. It does not show previous passwords automatically, add secrets to list views, or lift a field's re-verification requirement. Restricted results still require verification for the selected record. A manual Show or Hide changes the current display without rewriting the preference. Nested parts use their parent result and sensitivity rules. Configuring visibility is not a protection against screenshots or shoulder-surfing.

| Minimum level | Examples | Current behavior and limit |
| --- | --- | --- |
| General | Title, description, website | Usually readable while unlocked. A display selection or hidden flag can still change ordinary presentation. |
| Private | Identity data and contact details | A classification for personal data. It does not automatically mask or exclude values from search or formulas. |
| Confidential | Card number, IBAN, passport number | Masked in ordinary presentation; some scalar strings show the last four characters. Value search and formulas can still use eligible fields. |
| Secret | Password, OTP seed, bearer token | Concealed, excluded from value search, automatic title insertion and formulas. An explicit action can disclose it where the client and policy allow. |
| Restricted | SSH private key, refresh token, verification code | Interactive actions can require the master password again. CLI workflows unlock per run. Do not assume identical per-action re-verification across every surface. |
| Operation-only | Proposed use: non-exportable signing key | The model can block field copying. No built-in type defaults to it. Reveal/export and composite handling are not consistently blocked, so do not use it as a non-exportability guarantee. |

Known gaps to close before exposing stronger access controls: channel-specific handling of `hidden`, `copyable` and `exportable`; export of parts inside a whole value; formulas and titles that use confidential data; and stored-only retention fields. Enable only the disclosures necessary for a workflow. A new preview, formula, import, export or action must not bypass the minimum policy.

## 11. Autofill and credential intelligence

The browser extension can explicitly fill supported page fields in the current HTTP(S) tab. It rechecks the origin before injection and does not fill subframes. It uses semantic roles, so a custom schema can supply them. A catalog role alone does not guarantee a useful target: the extension does not match security-answer roles, and HOTP is not sent to the browser. Passkeys and OS-wide iOS, Android, and desktop autofill are not implemented. The macOS quick-access window is a separate interaction.

| Association mode | Current behavior |
| --- | --- |
| Host (default) | Same hostname, applying the saved matching preference for `www.` where relevant. |
| Registered domain | Same registrable domain and its subdomains, or host matching when needed. Use only when explicitly intended. |
| Origin | Scheme, host and port must match. |
| Exact URL | Match the address excluding the fragment. |
| Path | Match the same origin and path prefix on a path segment boundary. |
| Never | A matching Never association is ineligible for fill unless another eligible association matches. |

An explicitly HTTPS association does not match an HTTP page for the ordinary fill path. Other mismatches can require confirmation. Do not infer support for custom URL expressions or application identifiers from the stored URL. Authorization for WebAuthn relying parties would be independent of these options.

| Role family | Decide |
| --- | --- |
| Username, email, current password and OTP | Match websites separately from recipes. Distinguish one-time code from setup secret. Define whether and where a generated replacement should fill; do not repurpose the current-password role silently. |
| Name, address, organization, phone and birth date | Match visible fields on an approved page. Identify which source identity is intended, and do not fill every private field just because the schema has values. |
| Payment | Use scoped roles for cardholder, number, expiration and verification code. Decide whether high-sensitivity fields need their own confirmation or re-verification. |
| Custom mapping and future native autofill | Require the user to bind the field and authorize the target. Preserve origin and platform restrictions even when a custom role matches. |

## 12. Security dashboard

Current findings are local. They include weak, reused or old passwords; missing MFA or passkey for known sites; credential and certificate expiry; overdue rotation; weak keys; insecure URLs; duplicates; unused credentials; orphaned secrets; broken links; invalid fields; missing recovery information; unsupported schemas; and excessive scopes. Heuristics reflect available metadata, not proof of a breach or a compromised credential. Older does not always mean unsafe. The dashboard excludes archived or trashed records, applies an editable policy, and stores dismissals in vault settings.

Decide which date measures actual rotation, how scores and exceptions are explained, and what confidence is required before recommending a change. Compromised-password, compromised-email and device-trust monitoring are not built. Any external check needs an opt-in privacy design before it can inspect vault data.

## 13. Synchronization, sharing and recovery

| Capability | Current | Open decision or limit |
| --- | --- | --- |
| Folder or Git sync | Manually sync an eligible desktop vault. Git can connect an existing repository. The app can create a private GitHub repository using GitHub CLI. | No hosted sync service, direct WebDAV/S3 transport, or direct sync on iPhone/web/extension. Use encrypted backup transfer where sync is unavailable. |
| Merge and revisions | Encrypted files merge locally per item. Newer conflicting record edit wins. The earlier title and fields can go to history. Settings merge by choice. | No field-by-field record merge. HOTP counters and recovery-code checklists do not have a special concurrent-use merge. |
| Attachment sync and removal | Transfers encrypted chunks through the selected transport. A client can tell the file has not arrived. Deletion markers protect known state. | No independent resumable transfer service. A new device has no trusted rollback checkpoint. |
| Field-selective sharing | A separately encrypted file contains the chosen fields, not a hidden view of the full record. It uses a separate passphrase. | No recipient key exchange, automatic revocation, or link-based access. Expiry is advisory; a copy already opened cannot be recalled. |
| Shared team vault | A separate vault can be shared by sharing unlock information and a transport. Everyone with access can read and change it. | No roles, individual revocation, emergency grants, inheritance, or audited access history. |
| Recovery | Encrypted backups, recovery profiles, and High Security setup. A new independent vault, even with the same entered secret, is not a restored copy with the same profile. | Specify how users verify usable backups, store recovery material separately, and heal stale copies. Git history and old backups retain prior data. |

See [Sync](../sync.md) for transports, setup and failure recovery. See [threat model release requirements](../threat-model.md#requirements-for-synchronization-backends) before claiming rollback protection on a fresh device.

## 14. Import, export and interoperability

An imported password is kept as given, not silently regenerated. Where a source field has no matching destination, import can retain it as a concealed custom field instead of discarding it. Review warnings because not every source preserves sections, files, semantics or history. Do not assume imported content has granted action permissions.

| Source or format | Current handling |
| --- | --- |
| 1Password item JSON, 1PUX, CSV | The app can paste one item JSON record and can import supported files. 1PUX preserves supported structured content and attachments; CSV is a flat export. |
| LastPass, Codebook, Bitwarden, KeePass | LastPass/Codebook CSV, Bitwarden JSON, KDBX 4 and KeePass XML. Field and attachment coverage depends on the format. |
| Apple Passwords, Chrome/Google, Firefox | Supported CSV imports for saved logins. Not passkey transfer. |
| Dashlane, Proton Pass, Enpass, generic items | Supported vendor exports plus mapped CSV/JSON. Check source format and mapping before bulk import. |
| OTP URI, SSH, PEM, PKCS#12, environment files and Unix password stores | Supported secret and configuration imports. The read-only [`pass` adapter](../integrations.md#pass-stores) can also operate against existing stores without moving them first. |
| Credential Exchange | No supported passkey migration through Credential Exchange, CSV or generic JSON today. |

| Export | Current limits and user decision |
| --- | --- |
| Encrypted `.passcloud` backup | Native backup for restore. Use this for vault history and attachments rather than relying on a plaintext interchange file. |
| Plaintext JSON, CSV, KDBX | JSON and CSV are plaintext after export. KDBX has a distinct supported subset and protection. These formats are not full vault round-trips. JSON omits history and attached bytes. Review where these files will be written. |
| Schema JSON | One definition without records. Review literal defaults and metadata before sharing. |
| `.env`, SSH config, OTP URI | Formats for an explicit selection or supported record fields. Generated configuration is unencrypted and may disclose secrets. Exporting SSH config does not export private keys. |
| Attachment, recovery profile and emergency kit | Save attachments individually. Profile and backup serve different recovery purposes. An emergency kit may contain recovery information the user deliberately includes. |
| Not built | Separate encrypted JSON interchange bundle, bulk decrypted attachment export, and a package format beyond the schema definition. |

## 15. Extensibility

Schemas, formulas, field rules and collection layouts offer declarative customization today. There is no executable plugin system or general capability manifest. Proposed extensions include field types, editors/displays, validators, generators, layouts, actions, import and export adapters, sync providers, autofill providers and security rules.

Keep declarations separate from execution. A future executable extension needs reviewed capabilities, isolation and explicit consent for filesystem, network, clipboard, process and credential operations. Deny raw secret access by default. A copied schema must never carry an executable grant.

## 16. Product scope and parity

| Area | Current | Still open |
| --- | --- | --- |
| Manage | Templates, custom fields, collections, local validation, links, computed values, organization, attachments and local health. | Richer editors, granular history, schema migrations, per-view templates and policy consistency. |
| Retrieve | Shared command UI, desktop quick access where supported, terminal app, CLI, and browser Fill. | OS-wide providers, passkeys, device-backed access and safe automation of typed sequences. |
| Move data | Multi-format imports, native backup, separate definition export, folder/Git sync, field-selective shares. | Hosted sync, true recipient permissions, emergency access and consistent encrypted portability across all surfaces. |

These describe Passcloud, not a feature-by-feature audit of other products.

## 17. Implementation stack

| Layer | Current choice |
| --- | --- |
| Model, cryptography, local search and validation | Rust core and its own bounded validation and formula engines. Web builds use WebAssembly. |
| Storage and sync | Encrypted JSON items and file chunks over folder or browser storage. External folder transport or system Git moves encrypted data. No required database server. |
| Client state | Shared Rust app for interactive workflows, field editing, policies, and `Screen` state. |
| Graphical UI | Plain TypeScript, HTML and CSS. Tauri wraps the native apps. The PWA and extension use the same UI. |
| Terminal and automation | Rust CLI and Ratatui for full-screen terminal rendering. The SSH agent and authorized MCP operations are separate CLI surfaces. |

## 18. Open decisions and release gates

Use these as decisions, not as shipped requirements or a release schedule.

| Priority | Decide | Evidence needed |
| --- | --- | --- |
| Field disclosure | Which fields are visible, partially masked, excluded from search, copyable, exportable, or use-only. | Verify reveal, formulas, title generation, search, structured children, CLI, autofill and export against one policy. |
| Credential lifecycle | Which items retain histories, when use advances counters, how codes and passwords rotate, and which actions require re-verification. | Two-device HOTP/recovery-code conflict cases, per-field retention design, and platform clipboard behavior. |
| Schema migration | Rules for adding, retiring or changing a field type and merging concurrent schema edits. | Older clients and existing data round-trip without silent retyping, disclosure, or value loss. |
| Device and external access | Passkeys, native autofill, scoped access, secure storage and team permissions. | Protocol and platform testing, trusted origin matching, device memory measurements and explicit authorization flows. |
| Sync and sharing | Which transports and recovery guarantees are acceptable for a public release. | Fresh-device rollback limits, interrupted transfers, stale schema and tombstone behavior, backups, and clear disclosure of retained copies. |
| Security verification | Independent review prior to recommending real credentials in a public release. | Review derivation/storage, parser limits, privileged operations, and cross-client enforcement. Development builds need not imply signed public distribution. |

## 19. Non-negotiable principles

1. Use the same declarative schema model for built-ins and custom records. Treat specialized integrations as code with explicit permissions, not effects of a template name.
2. Keep storage, semantics, editing and display independent. A cosmetic control change must not corrupt recorded values or relax access.
3. Give records and fields stable identities. Keep custom fields local to a record when they do not belong in the entire collection.
4. Keep definitions portable without including record contents. Make backup, restore, and plaintext export distinct, intentional operations.
5. Encrypt user content and historical values. Process search, validation and computed values in an authorized, unlocked client. Do not promise secrecy for public headers or transport metadata.
6. Reference credentials rather than duplicating them. A link does not grant access across vault boundaries or rotate a remote credential.
7. Keep execution, network access and secret disclosures explicit and scoped. A display, derived field, integration or import cannot weaken policy.
8. Keep the vault usable without a cloud account. Distinguish future requirements from what has been implemented and verified.
