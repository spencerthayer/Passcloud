# Data model and retrieval: plans from 2026-12-07

Recovered from the planning session; they were only ever in chat. Superseded where they conflict with the
current code: keys are KMAC with a wrapped data key (not HMAC), v3 recipes are gone, and the core is Rust
(not TypeScript). The requirements they answer are in `docs/requirements/`.

# Part 1: data model

## Physical model

One fixed file layout. No new SQL table per collection. GitHub, iCloud, Dropbox, and Google Drive only move these files.

| Path | Plaintext? | Contents |
|---|---|---|
| `<vaultId>/vault.json` | Yes | `{format, version: 4, vaultId, check}` only |
| `<vaultId>/items/<id>.pc` | No | One encrypted item |

`vaultKey = HMAC(masterKey, "passcloud-v4/vault/" + vaultId)`. Item AAD is `passcloud-item-v4|<vaultId>|<itemId>`. Pad plaintext to 512 bytes. Nothing is wrapped. Anyone with that vault's master and the files can open it. There is no per-user key envelope.

Item id is 26-character lowercase Crockford base32 (128 bits). Inside the ciphertext, `kind` is one of `record`, `schema`, `folder`, `view`, `meta`, `attachment`. The git remote cannot tell them apart.

Device-local state never enters an item: `lastUsed`, auto-lock, clipboard timeout, theme, command history, and sync credentials (git token, Google refresh token). A test must fail if a sync token appears in item JSON.

## Record

A record is not a hardcoded category. Built-in types and user types are the same schema.

```ts
interface Record {
  id: ItemId
  schemaId: string
  schemaVersion: number
  title: string
  tags: string[]
  folderId?: ItemId
  favorite: boolean
  archived?: boolean
  fields: { [key: string]: FieldValue }
  customFields: CustomField[]
  attachments: { id: ItemId; filename: string; contentType: string; size: number }[]
  actions?: ActionSequence
  created: Hlc
  updated: Hlc
  history: Revision[]          // cap 20
  deleted?: { at: Hlc }
}

type FieldValue =
  | { mode: "derived"; recipe: Recipe }
  | { mode: "stored"; value: JsonValue; secret: boolean }
  | { mode: "reference"; recordId: ItemId }
  | { mode: "empty" }
```

`lastUsed` is not on the record. Recent is device-local.

A derived field stores the recipe and no secret string. The recipe snapshots `site` and `login`. Renaming the record does not change the password. v3 recipes are `SiteConfig` plus an optional pinned year, and only those are passed to `generate()`. These recipe kinds are persisted and not computed in this model: `answer`, `identity`, `ssh-ed25519`, `token`. There is no derived BIP-39 seed. An existing seed is a stored secret.

These semantics cannot be derived: TOTP seed, recovery code, card number, card expiration, card CSC, bank account, routing number, IBAN, government id, passkey key material. A site-assigned password is stored. An imported password is stored until the user explicitly rotates it to a recipe.

Custom fields are Codebook labels: stable id, label, storage type, secret flag, value. Unknown import columns become custom fields and are treated as secrets. A custom field may be derived only when its storage is `string` or `text`. It cannot be a reference, a card number, or a TOTP seed, because those have no recipe kind.

Storage types are a closed set: `string`, `text`, `integer`, `decimal`, `boolean`, `date`, `datetime`, `bytes`, `json`, `reference`, `list`. Identifiers (cards, phones, account numbers) are strings.

Interface tokens are a closed set: `input`, `textarea`, `password`, `select`, `toggle`, `date`, `record-picker`. Display tokens: `text`, `concealed`, `badge`, `otp`, `mono`, `date`. A display cannot clear `secret` or the re-enter-master requirement.

Conditions are equality only: `{ field, equals }`. No JavaScript. Validation is min, max, length, a pattern of at most 200 characters, and `oneOf`.

References point at an item id in the same vault. They have no vault id, so they cannot cross a vault boundary. One SSH key record is referenced by many servers. Rotating the key record does not by itself change `authorized_keys` on the servers.

Codebook's Secret Agent is a declarative sequence, not a shell:

```ts
type ActionStep =
  | { op: "type-field"; fieldKey: string }
  | { op: "key"; key: "tab" | "enter" | "space" }
  | { op: "delay"; ms: number }   // 0..10000
```

Any other op is rejected. Imported templates cannot add a command or a network call.

Attachments are their own encrypted items, capped at 1,000,000 bytes. No chunking in this model.

Folders, tags, and schemas are different things. Tags are strings on the record. Tag colors live in the encrypted vault `meta` item. A folder is a hierarchy. A view is a saved filter over schema, tag, folder, favorite, stored-secret, and a query matched against title and tags only, not secret values. Favorites are a boolean. Archive is a flag. Trash is a tombstone.

Website match is a closed set on each binding: `origin`, `host`, `domain`, `never`. There is no custom URL pattern.

## Merge

Each item merges on its own. Compare `updated` as `wall:counter:device`. The newer record is the provisional winner. The loser is appended to `history`, then the cap drops the oldest.

The result is `{ result, conflicts, provisional }`.

- Differing secret or text fields are conflicts. `provisional` stays true. The UI must not call that resolved. Charm screen 16.
- A delete on one side and an edit on the other is always a conflict, even though the newer side is the provisional result.
- Recovery codes merge by code. `used` is OR. Once used, it stays used. A used-flag difference alone is not a conflict.
- `merge: "max"` exists for a future counter. No built-in field uses it. HOTP is out, so there is no counter to last-write-wins.

## Personal templates

Same schema system for all of these. Version 1. No record category is a TypeScript union.

| Schema | Fields |
|---|---|
| login | websites, username, password (derivable), totp (stored), note, recovery codes |
| password | password, note |
| secure-note | concealed note |
| identity | name, email, phone, birth date, address, organization, username |
| address | street, city, region, postal code, country |
| credit-card | name, number, expiration, CSC, PIN, note |
| bank-account | institution, checking/savings/other, account, routing, IBAN, PIN, note |
| passport | name, government id, country, issued, expires, note |
| driver-license | name, government id, region, expires, note |
| government-id | name, id, note |
| email-account | email, username, password, IMAP host/port, SMTP host/port, note |
| server | hostname, port, username, authentication (`password` or `ssh-key`), conditional password or SSH reference, note |
| database | engine, hostname, port, database, username, password, note |
| ssh-key | private (derivable or stored), public, fingerprint, note |
| wifi | SSID, security, password, note |
| software-license | product, license key, seats, expires, note |
| membership | organization, member id, PIN, expires, note |
| insurance | provider, policy number, group, phone, note |
| health-insurance | provider, member id, policy number, group, phone, note |
| instant-message | service, username, password, note |
| passkey | relying party, credential id, user handle, key material (`copyable: false`). Store only. No WebAuthn ceremony |
| custom | no fields. Codebook-style labels go in `customFields` |

## Import and sync

LastPass CSV columns `url, username, password, totp, extra, name, grouping, fav` become a login record of stored values, never recipes. `grouping` is a folder name. Any other column becomes a secret custom field. `fav === "1"` is favorite.

A v3 `SiteConfig` becomes a login whose password is `{ mode: "derived", recipe: { kind: "v3", config } }` with `site` and `login` copied onto the recipe. The mapper does not call `generate()`.

Sync targets are device-local config, not item fields: `local`, `folder` (iCloud, Dropbox, Syncthing), `git` (remote, branch, token or SSH, folder-per-vault or repo-per-vault), `google-drive`. Web git is unavailable because git hosts send no CORS headers. Generating and unlocking do not use the network. Health stays local. No breach API.

## Cuts

Out of this model, so a later generator does not invent them: enterprise controls, emergency access, link sharing, recipient key wrapping, formula and rollup engines, derived seeds, HOTP, breach lookups, biometrics, a remembered master key, dynamic SQL, a sync server, and executable plugins. Passkey sign-in, SSH agent, and autofill injection are later. The fields they need are already here.

The item union in `.agents/plans/2026-12-02_223600-v4-phase-1-foundation.plan.md` is too small. Do not implement that plan's `t03-item-model` as written. No ticket id showed up. Product work stays on the current branch `redesign-v4-vault`.

# Part 2: retrieval

## Three modes, one core

| Mode | Job | Client |
|---|---|---|
| Model | Schemas, fields, relationships | Desktop, TUI |
| Manage | Records, health, import, sync | Desktop, TUI, mobile |
| Execute | Search, default action, clipboard, autofill | Palette, CLI, extension |

The full vault is not required to copy a password. Execute clients share one in-memory session. They do not each store the master key. A background service is a later client. This model only forbids a second persisted key.

The stack stays TypeScript. Ratatui is not adopted. Charm's command dock is the desktop execute surface.

`generate()` is unchanged. Argon2id is not weakened to hit a latency target. The targets below exclude unlocking and sync.

## What is searchable

After unlock, an in-memory index holds only:

- title, aliases, tags, schema id, vault name
- field keys and labels
- non-secret URLs
- application ids, project name, directory prefixes
- flags: favorite, has OTP, has attachment

Secret values never enter that index and are never written to disk as an index. Username may be in the unlocked memory index. Passwords, TOTP seeds, card numbers, and recovery codes may not.

```ts
interface SearchQuery {
  text: string[]
  fieldHint?: "password" | "username" | "otp" | "pin" | "note"
  type?: string
  vault?: string
  tag?: string
  expired?: boolean
  expiresWithinDays?: number
  has?: "otp" | "attachment"
  missing?: "mfa"
  related?: string
  field?: string
  riskMin?: number
  action?: string
}
```

`github password` is a text match plus a field hint. The hint selects the default action. It does not search the password. Unknown `key:value` tokens stay text. There is no secret-value operator.

Structured filters are hard filters. Ranking runs only on what remains.

## Frecency

Usage is one decayed count, not a raw frequency plus a separate recency bonus. Otherwise old heavy use buries yesterday's record.

```
weight = Σ exp(-(now - event.at) / halfLife)
score  = textMatch * (1 + weight)
       + 0.5 if favorite
       + 0.25 if this is the active vault
       + 0.75 if app, URL, project, or directory matches
       + manualWeight
```

Default half-life is 30 days. `textMatch` is 1 only when every token is a case-insensitive subsequence of title, alias, tag, label, or URL. Otherwise the record is out.

Context is why `prod` in a terminal prefers the production SSH record, and the same query in a browser prefers the production site. Those signals are fields on the record, encrypted with it:

```ts
interface RecordContext {
  applications: string[]
  project?: string
  directories: string[]
}
```

A usage event is device-local. It is not in the git vault.

```ts
interface UsageEvent {
  recordId: ItemId
  fieldKey?: string
  action: ActionId
  at: number
}
```

A parsed event with `value`, `secret`, `otp`, or `password` is rejected. The row stores which field was copied, never what was copied.

Aliases live on the record (`aliases: string[]`) and sync with it. Command aliases are device-local expansions of the search string (`gh` → `github`). They are not shell commands.

## Default action

Resolution order: record override, then application context, then schema, then the field hint.

| Schema | Browser | Terminal or palette |
|---|---|---|
| login | autofill | copy password |
| password | copy | copy |
| totp field | copy OTP | copy OTP |
| ssh-key | copy public key | authenticate |
| server, database | open record | connect |
| credit-card, identity | autofill | copy the primary field |
| secure-note | open | open |
| wifi | show QR | copy password |
| software-license | copy license | copy license |
| env profile | open | inject |

`copy-otp` is allowed on a TOTP field. `copy-field` on that field is not, because that would copy the seed. Passkey material stays `copyable: false`. Enter runs the resolved action and the palette closes. Shift+Enter opens the record. Shortcuts are device-local and remappable. The proposed Alt-key defaults are data, not a security boundary.

## Clipboard and process grants

Password clipboard lifetime defaults to 30 seconds. An OTP clears at `min(30s, seconds left in the code)`. Clear only if the clipboard still holds that value. Never restore the previous clipboard contents. Never log the copied value.

An env profile stores references only: `{ name, recordId, fieldKey }`. A process grant stores an executable name, not a command line. `=`, spaces, and paths are rejected. Arguments are typed at run time and are not saved. `vault copy` writes the clipboard. Search output is metadata. A secret on stdout requires an explicit reveal and is not the default. Secrets are not command-line arguments.

## Unix pass

pass, pass-otp, gopass, and passage are compatibility providers, not native vaults. Their directory names are plaintext. The native `vault.json` must not gain that exposure.

Import of an already-decrypted entry:

- first line → stored password, never a recipe
- an `otpauth://` line → stored TOTP seed
- remaining lines → note
- relative path → title

Adapter mode reads the external store at query time. It does not become a schema, a relationship, or an encrypted document. GPG and age decryption stay outside this model. KeePass KDBX is a later parser, not this one.

## Where the new objects live

| Object | Place |
|---|---|
| Aliases, context, default-action override, env profile | Encrypted item |
| Usage, frecency weights, manual weights, command aliases, shortcuts, clipboard policy | Device-local |
| External store path and kind | Device-local |
| Search index | Memory after unlock |
| Session grant `{ clientId, vaultIds, expiresAt }` | Memory only. No key bytes. Not written to disk |

GitHub, iCloud, Dropbox, and Drive still move only `vault.json` and `items/*.pc`.

## Targets that are not this model's job

Palette under 100 ms, search updates under 16 ms, OTP under 20 ms, clipboard under 50 ms. Those are client targets after the vault is already unlocked. This model does not schedule them and does not change the KDF to chase them.

The phase-1 item union is still too small for this. Product work stays on `redesign-v4-vault`.
