# Passcloud cryptography

This is the normative specification of derivation suite `passcloud-kmac-1`, profile format 1, vault format 4 and archive format 4. It is enough to reproduce every Passcloud output without its source. `crates/passcloud-core/tests/vectors.json` pins it, and `scripts/verify-vectors.ts` reproduces those vectors from this document alone.

Passcloud has not had an independent cryptographic audit. It is built to resist known classical and quantum attacks on symmetric cryptography. It is not "quantum-proof", and nothing here protects against attacks not yet known.

## 1. Versions

These change independently.

| What | Identifier | Current |
|---|---|---|
| Application | crate and package version | 4.x |
| Derivation suite | `suite` in a profile | `passcloud-kmac-1` |
| Profile format | `profile.version` | 1 |
| Recipe kind | the key of a recipe object | `site` |
| Recipe encoding | the name `passcloud.recipe.1` | 1 |
| Vault format | `version` in `vault.json` and `v` in item files | 4 |
| Archive format | `version` in a `.passcloud` file | 4 |
| Share format | `version` in a `.passcloud-share` file | 1 |

Rules:

- A suite never changes. Anything that would change an output is a new suite or a new recipe kind.
- An unknown suite, recipe kind or format version is refused. It is never read as a known one. An item file that does not parse is left on disk untouched.
- A new output-affecting option needs a new recipe kind, not a new field in `site`: older software ignores unknown fields.

## 2. Primitives

| Purpose | Algorithm | Standard | Rust crate |
|---|---|---|---|
| Keys from the master password | Argon2id, version 0x13 | RFC 9106 | `argon2` |
| Key derivation | KMAC256 | SP 800-185, used as in SP 800-108r1 §4 | framing in `kmac.rs` over `cshake` |
| Deterministic random bytes | KMACXOF256 | SP 800-185 | same |
| Encryption | AES-256-GCM, 96-bit nonce, 128-bit tag | SP 800-38D | `aes-gcm` |
| Checksums | SHA3-256 | FIPS 202 | `sha3` |
| Randomness | the operating system's generator; `crypto.getRandomValues` in WebAssembly | | `getrandom` |

All are RustCrypto crates (MIT or Apache-2.0) and build natively and for `wasm32-unknown-unknown`. RustCrypto publishes no KMAC crate, so Passcloud writes KMAC's key and length framing (SP 800-185 §4.3) over `cshake`, and checks it against NIST's KMAC256 and KMACXOF256 samples 4 to 6. No permutation, hash, cipher or password hash is implemented here.

No public-key cryptography is used.

## 3. Notation and encodings

- `a || b` is concatenation. `u32(n)` and `u64(n)` are big-endian.
- Ranges exclude their end: `0..n` is 0, 1, …, n − 1.
- A salt is used as its 16 or 32 decoded bytes, not as its base64 text, unless a formula says otherwise.
- `utf8(s)` is the UTF-8 encoding of `s`.
- `field(x) = u32(len(x)) || x`, with `len` in bytes.
- `fields(name, a, b, …) = field(utf8(name)) || field(a) || field(b) || …`. Every multi-part input uses this, so no two lists of values give the same bytes.
- `KMAC256(K, X, L, S)` and `KMACXOF256(K, X, S)` are as in SP 800-185, with `L` in bits and `S` the UTF-8 customization string.
- Base64 is RFC 4648 §4, with padding. Base32 is RFC 4648 §6, **lowercase**, without padding.
- An ID is 16 random bytes in base32: 26 characters of `a-z2-7`.
- JSON files are written compactly and end with one newline. Readers accept any JSON spelling.

### 3.1 Customization strings

Every derived key has its own.

| String | Key | Use |
|---|---|---|
| `passcloud.kmac.v1.site` | generation root | the key of one site recipe |
| `passcloud.kmac.v1.stream.<type>` | a site key | the random bytes for that type |
| `passcloud.kmac.v1.fingerprint` | generation root | the fingerprint key |
| `passcloud.kmac.v1.stream.fingerprint` | the fingerprint key | the random bytes for the words |
| `passcloud.kmac.v1.vault-kek` | vault Argon2id output | the key that wraps the data key |
| `passcloud.kmac.v1.record` | vault data key | the key of one write of one item |
| `passcloud.kmac.v1.share` | a share's derived key (§12) | the key of one share |

The generation root is never used as an encryption key.

## 4. Profiles

A profile is public. It decides, together with the secrets, every password.

```json
{
  "format": "passcloud-profile",
  "profile": {
    "version": 1,
    "profileId": "<ID>",
    "suite": "passcloud-kmac-1",
    "securityMode": "standard",
    "argon2": { "version": 19, "memoryKiB": 65536, "iterations": 3, "parallelism": 4, "outputBytes": 64, "salt": "<base64, 16 bytes>" }
  },
  "vaultKdf": { "version": 19, "memoryKiB": 65536, "iterations": 3, "parallelism": 4, "outputBytes": 64, "salt": "<base64, 16 bytes>" }
}
```

This is the exported profile file. `vault.json` holds the same `profile` object, and `vaultKdf` under the name `kdf`.

- `securityMode` is `standard` or `highSecurity`.
- Both salts are independent random 16 bytes.
- The accepted Argon2id settings are exactly: version 19, `memoryKiB` 65536, 131072 or 262144, 3 iterations, parallelism 4, 64 output bytes. Anything else is refused **before** memory is set aside.
- Unknown fields are refused.
- A `profile` is never changed in place. Other settings mean another profile, and other passwords. `vaultKdf` may change (§8.4) without changing any password.

The profile file holds no secret and nothing a guessed password can be tested against. A `vault.json` and a `.passcloud` file do (§8).

## 5. Keys

```
P    = utf8(NFC(master password))         must not be empty
K    = recovery secret (32 bytes) in highSecurity mode, else empty

root = Argon2id(P, S = profile.argon2.salt, K, m, t = 3, p = 4, T = 64)
kv   = Argon2id(P, S = vaultKdf.salt,       K, m, t = 3, p = 4, T = 64)
kek  = KMAC256(kv, "", 256, "passcloud.kmac.v1.vault-kek")
```

Associated data `X` is empty. The two Argon2id runs use their own `m`.

`highSecurity` without the recovery secret is an error, and so is a recovery secret for a `standard` profile. There is no password-only path to a high-security profile.

The 64-byte root is as strong as its inputs. A master password with 40 bits of entropy gives a root with at most 40 bits.

### 5.1 Recovery secret

32 random bytes, generated by Passcloud, never derived from the password and never written by Passcloud into a vault, profile or backup.

Written form:

```
check = first 4 characters of base32(SHA3-256(fields("passcloud.recovery-secret", secret))[0..5])
body  = uppercase(base32(secret) || check)            52 + 4 = 56 characters
text  = "PC1-" || body in groups of 4 joined by "-"
```

Readers drop Unicode White_Space and `-`, ignore case, require the `PC1` prefix and a matching check, and require the unused base32 bits to be zero.

### 5.2 Fingerprint

Two words that show a mistyped master password. About 26 bits. Not authentication.

```
fk     = KMAC256(root, "", 512, "passcloud.kmac.v1.fingerprint")
stream = KMACXOF256(fk, "", "passcloud.kmac.v1.stream.fingerprint")
words  = WORDS[stream.below(7776)] + " " + WORDS[stream.below(7776)]
```

It is shown, never stored or sent.

## 6. Passwords

### 6.1 Random numbers

The stream is read 4 bytes at a time, as big-endian `u32`.

```
below(n):  limit = 2^32 - (2^32 mod n); read x until x < limit; return x mod n
pick(list) = list[below(len(list))]
```

### 6.2 Normalization

`space(c)` is JavaScript's `trim` set: Unicode White_Space, without U+0085, plus U+FEFF.

```
fold(s) = NFC(lowercase(trim_space(NFC(s))))        lowercase is the full Unicode default mapping
tidy(s) = trim_space(NFC(s))
```

A recipe carries two flags, both false unless the user turned the matching setting off when the account was made: `keepWww` and `exactLogin`.

Both rules are applied again to their own result until nothing changes, so that a saved name makes the password its input made: `www.www.example.com` and `example.com..` are `example.com`.

```
site_once(input, keepWww):
  raw = fold(input)
  if raw contains no "://" and (raw contains a space(c) or no "."): return raw
  host = WHATWG URL hostname (no port) of raw, or of "https://" + raw if it has no "://"
  if parsing fails or the host is empty: return raw
  remove one trailing "."; then, unless keepWww, one leading "www."; return it

login = fold repeated until unchanged, or tidy if exactLogin
site  = site_once repeated until unchanged
```

So `https://www.GitHub.com:443/login?x` is `github.com`, and `My Bank` is `my bank`.

By default logins are case-insensitive and a leading `www.` is ignored. Both merge identities that a site could in principle keep apart. That is deliberate: a phone's automatic capital must not make another password. Each can be turned off in the settings (§7.4). The flags live in the recipe, so changing a setting changes no saved password.

Stability relies on the Unicode normalization and case-mapping stability policies, which cover assigned characters. Input with unassigned code points may differ between Unicode versions.

### 6.3 Recipe

| Setting | Values |
|---|---|
| `type` | `password`, `pin`, `username`, `phrase`, `pronounceable`, `diceware` |
| `length` | password: 8, 12, 16, 24, 32, 64. pin: 4, 6, 8. diceware: 4 to 8. Others ignore it |
| `counter` | 1 to 2^53 − 1 |
| `yearly` and `year` | year 1 to 9999; the current year unless the recipe pins one |
| `unique`, `alpha`, `numeric`, `separateLookalikes`, `special`, `extended` | booleans, used by `password` only |

The default is a 16-character password with every option on except `extended`, counter 1, not yearly.

In an item, a recipe is `{"site": {"profile": "<profileId>", "site", "login", "counter", "type", "length", "yearly", "unique", "alpha", "numeric", "separateLookalikes", "special", "extended", "keepWww"?, "exactLogin"?, "year"?}}`. The two flags are left out when false. A recipe whose `profile` is not the open vault's is refused.

Errors, checked in this order, with the message shown:

| Condition | Message |
|---|---|
| the normalized site is empty | `Enter a site.` |
| `counter` out of range | `Counter must be a whole number ≥ 1.` |
| the type has a length and `length` is not offered | `Pick a length.` |
| `yearly` with a year out of range | `Year must be between 1 and 9999.` |
| password with no set enabled | `Enable at least one character set.` |
| `unique` and `length` greater than the pool of N | `Only N distinct characters are enabled; turn off "No repeats" or enable more sets.` |

```
recipe = fields("passcloud.recipe.1",
    utf8("passcloud-kmac-1"),
    utf8(type),
    utf8(site(recipe site, keepWww)),
    utf8(login(recipe login, exactLogin)),
    u64(counter),
    yearly ? u32(year) : "",
    type has a length ? u32(length) : "",
    type == password ? one byte of options : "")

options: bit 0 unique, 1 alpha, 2 numeric, 3 separateLookalikes, 4 special, 5 extended

sk     = KMAC256(root, recipe, 512, "passcloud.kmac.v1.site")
stream = KMACXOF256(sk, "", "passcloud.kmac.v1.stream." + type)
```

The site and login inside `recipe` are normalized, so spellings of one account agree. Only settings that affect a type are in its bytes.

### 6.4 Character sets

```
LOWER      = abcdefghijklmnopqrstuvwxyz
UPPER      = ABCDEFGHIJKLMNOPQRSTUVWXYZ
DIGITS     = 0123456789
SPECIAL    = !@#$%^&*_-=+`~()[]{};:'",.<>?/\|          (32 characters)
EXTENDED   = ¡¢£¤¥¦§¨™©®ª°±µ¿×÷                        (18 code points)
LOOKALIKES = _iIlL1|oO0
WORDS      = the EFF large wordlist, 7776 words in its order (crates/passcloud-core/src/wordlist.txt)
```

Lengths count code points.

### 6.5 Types

**password.** `sets` is a list of up to five sets, in this order and only if enabled: LOWER, then UPPER (two sets, both from `alpha`), DIGITS (`numeric`), SPECIAL (`special`), EXTENDED (`extended`). `pool` is the sets concatenated. Errors are in §6.3.

```
repeat:
  if unique:  c = copy of pool
              for i in 0..length-1: j = i + below(len(pool) - i); swap c[i], c[j]
              draw = c[0..length]
  else:       draw = length × pick(pool)
until every set has a character in draw
  and (not separateLookalikes or no two adjacent characters of draw are both in LOOKALIKES)
return draw
```

Every string that satisfies the settings is equally likely. The stream is not reset between attempts. For every offered length and option combination, at least one attempt in twenty succeeds.

**pin.** `length × pick(DIGITS)`.

**username.** `pick(LOWER)`, then `11 + below(5)` times `pick(LOWER || DIGITS)`.

**pronounceable word of n letters.**

```
VOWELS     = a e i o u ai ea ee oo ou io
CONSONANTS = b c d f g h j k l m n p r s t v w z ch sh th ph st
ONSETS     = br cr dr fr gr pr tr bl cl fl pl sl

word = ""; vowel = (below(2) == 0)
while len(word) < n:
  room  = n - len(word)
  units = vowel ? VOWELS : (CONSONANTS, followed by ONSETS if room > 2)
  word += pick(units whose length <= room)
  vowel = not vowel
```

**phrase.** `count = 4 + below(5)`; `count` words, each of `3 + below(6)` letters (the length drawn before its word); joined with spaces, first letter uppercased, then `.`.

**pronounceable.** `first = 5 + below(6)`; two words of `first` and `15 - first` letters, each with its first letter uppercased, joined with one space: 16 characters.

**diceware.** `length × pick(WORDS)`, joined with spaces.

### 6.6 Strength

The entropy of a generated password is at most the smaller of its output space and the entropy of the secrets behind it. A 16-character password (about 100 bits of output space) from a 50-bit master password is a 50-bit secret. All passwords of a profile together hold no more independent entropy than the master password and recovery secret.

| Type | Output space |
|---|---|
| password, 16 characters, default sets | about 100 bits; slightly under `16·log2(94)` because of the constraints |
| diceware, 6 words | 77.5 bits |
| pronounceable | about 48 bits |
| pin, n digits | `n · log2(10)` bits: 13 to 27 |

## 7. Vault

A folder:

```
vault.json
items/<item ID>.pc
attachments/<content ID>.<n>.pc
.lock                 an advisory lock between programs, empty
```

`0700` for folders and `0600` for files on macOS and Linux. Each write goes to a temporary file that is renamed into place. In a browser each file is one `localStorage` entry.

### 7.1 Header

```json
{ "format": "passcloud-vault", "version": 4, "vaultId": "<ID>", "revision": 1,
  "profile": { … §4 … }, "kdf": { … as vaultKdf … },
  "key": { "iv": "<base64, 12 bytes>", "ct": "<base64, 32 + 16 bytes>" },
  "checksum": "<base64, 32 bytes>" }
```

The **data key** is 32 random bytes made when the vault is. Let

```
argon(x) = u32(19), u32(memoryKiB), u32(3), u32(4), u32(64), salt           six fields
aad = fields("passcloud.vault-header",
    u32(4), utf8(vaultId), u32(revision),
    u32(profile.version), utf8(profileId), utf8(suite), utf8(securityMode), argon(profile.argon2),
    argon(kdf))

key      = AES-256-GCM(kek, iv, data key, aad)
checksum = SHA3-256(fields("passcloud.vault-header.checksum", aad, utf8(key.iv), utf8(key.ct)))
```

`key.iv` and `key.ct` enter the checksum as their base64 text.

Opening `key` is the only test of the master password. The checksum only tells a damaged file from a wrong password; a person who edits the header can recompute it, and then `key` fails to open, because every field is in `aad`.

### 7.2 Items

`items/<id>.pc`:

```json
{ "v": 4, "salt": "<base64, 32 bytes>", "iv": "<base64, 12 bytes>", "ct": "<base64>" }
```

`salt` and `iv` are new random bytes for every write.

```
rk  = KMAC256(data key, fields("passcloud.record", utf8(vaultId), utf8(itemId), salt), 256, "passcloud.kmac.v1.record")
aad = fields("passcloud.item", u32(4), utf8(vaultId), utf8(itemId))
ct  = AES-256-GCM(rk, iv, plain, aad)
plain = u32(len(json)) || json || zero bytes up to a multiple of 512
```

The item's `id` inside `json` must equal `<id>`.

**Nonce and key use.** Every write derives its own AES key from a 256-bit random salt, so one AES key encrypts one message. Devices that cannot see each other, and a vault restored from a backup, cannot repeat a key and nonce pair without repeating a 256-bit random value. The per-key limits of SP 800-38D are never approached and no counter is kept. `kek` encrypts one message per vault creation or rekey.

### 7.3 Item JSON

camelCase. `{id, template: "login" | "settings", title, site?, tags[], favorite, fields[], created, updated, history[], deleted, purged?}`. A field is `{id, label, kind: "username"|"password", value}`; a value is `{"mode": "stored", "text", "secret"}` or `{"mode": "derived", "recipe": {…}}`. Times are `milliseconds:count:writer`. Unknown fields of an item, revision or field are preserved.

### 7.4 Settings

One item with `template: "settings"` and the fixed ID `settingsaaaaaaaaaaaaaaaaaa` holds vault settings, including `loginIgnoresCase`, `ignoreWww`, `askForSecret`, `profileSaved`, `autoLockMinutes` (defaults to 15; zero disables the timer) and `lockOnDeviceEvents`. The timer and the device switch merge independently. Older `autoLockOnSystem: true` is read as device locking with no timer. The item is encrypted, synced and backed up, and is never listed as an account. A profile file carries the same object, so a device set up from it alone uses the same settings; applied from a profile file it is dated before every edit, so a backup's copy wins.

### 7.5 This device's mirror

The Mac, iPhone and terminal apps keep a second copy of the encrypted files outside the vault folder. On opening and on every change seen:

- an item the mirror holds that is newer than the folder's, or missing from the folder, is merged and written back, the older version going into history;
- a `vault.json` with a lower `revision` than the mirrored one of the same vault and profile is replaced by it, and unlocking uses the newer settings;
- a folder whose vault is gone can be written back from the mirror with the master password.

A mirror of a different `vaultId` is discarded. See the threat model for what this does not cover.

### 7.6 Attachments

A file attached to a record is kept apart from it. The record holds, encrypted with the rest of it, the value

```json
{ "id": "<content ID>", "series": "<ID>", "name": "scan.pdf", "type": "application/pdf",
  "size": 12345, "sha3": "<base64, SHA3-256 of the content>", "added": 1766500000000 }
```

`id` names one content, which never changes once written. `series` is the same for every revision of one attachment; earlier revisions are in the record's history.

The content is cut into `total = max(1, ceil(size / 1048576))` chunks of 1,048,576 bytes, the last one shorter. Chunk `n`, counted from 0, is `attachments/<id>.<n>.pc`:

```json
{ "v": 4, "added": 1766500000000, "salt": "<base64, 32 bytes>", "iv": "<base64, 12 bytes>", "ct": "<base64>" }
```

```
ck    = KMAC256(data key, fields("passcloud.chunk-key", utf8(vaultId), utf8(id), salt), 256, "passcloud.kmac.v1.record")
aad   = fields("passcloud.chunk", u32(4), utf8(vaultId), utf8(id), u32(n), u32(total), u64(added))
ct    = AES-256-GCM(ck, iv, plain, aad)
plain = the chunk's content || zero bytes up to a multiple of 512, at least 512
```

As with items, every write has a new `salt` and `iv`, so one AES key encrypts one message. A chunk of another vault or content, at another place, or among another number of chunks does not open. A reader also requires each chunk to have the length `size` gives it, and the whole to have the digest `sha3`; `size`, `sha3` and `total` come from the record, which is authenticated as an item.

Someone who reads the folder learns the number of attachments, each one's size rounded up to 512 bytes, and when it was added.

Limits: 32 MiB for one attachment; 256 MiB and 10,000 contents for all that records and their history refer to. Content no record refers to is removed when the record holding it is deleted, or by a sweep once it is 7 days old (`added`), and never while an item file does not open. A mirror (§7.5) holds the chunks too.

## 8. Archives, restore, import

### 8.1 Archive

A `.passcloud` file:

```json
{ "format": "passcloud-archive", "version": 4, "header": { … vault.json … }, "items": { "<id>": { … item file … } },
  "attachments": { "<content ID>": [ { … chunk 0 … }, { … chunk 1 … } ] } }
```

`attachments` is left out when there are none. It holds the chunk files of every content the included items refer to; one that is missing or damaged in the vault being exported is left out. An archive is at most 512 MiB. Restore and import check every chunk they take before writing anything, and import seals chunks again under the open vault's data key and `vaultId`.

Deleted items are not included. It can be opened with the master password (and recovery secret), so it is also a target for offline guessing.

### 8.2 Restore

A new device is set up from a profile file or an archive. Item files already in the folder without a `vault.json` are opened with the new vault's data key and merged, the newer edit winning; if any does not open, nothing is written. A profile file gives a new vault (new `vaultId` and data key) with the same profile and `vaultKdf`. An archive gives its vault: header and items as they are.

### 8.3 Import

Refused unless the archive's `profile` equals the open vault's: another profile would turn the same recipes into other passwords. If its `kdf` equals the open vault's, the vault's `kek` opens it; otherwise the master password is asked for again. Either way the archive must have been locked with the open vault's master password and recovery secret: its generation root has to be the same, since its recipes would otherwise make other passwords. Every archive item must open, and none may stand for an item file that does not open here, or nothing is imported. Items merge one by one, the newer edit winning, except that an item deleted here comes back from the backup: that is what restoring is for.

### 8.4 Rekey

A new `kdf` salt (and optionally memory size) wraps the same data key, and `revision` goes up by one. The current password is verified first. No item and no password changes. Earlier copies of `vault.json` still open with the old settings and give the same data key: rekeying does not protect old copies.

To change the data key, make a new vault from the profile file and import a backup.

## 9. Planned recipe kinds

Not implemented. Each gets its own recipe kind, encoding name and customization strings, and vectors before release.

| Kind | Derivation | Note |
|---|---|---|
| `answer` | `passcloud.kmac.v1.answer` | security question answers |
| `identity` | `passcloud.kmac.v1.identity` | throwaway identity fields |
| `token` | `passcloud.kmac.v1.token` | 128, 256 or 512 bits as hex, base32 or base64url; 256 by default. A 512-bit token from a human password does not have 512 bits of entropy |
| `ssh-ed25519` | `passcloud.kmac.v1.ssh-ed25519` | **Ed25519 is not post-quantum.** Deriving its seed with KMAC does not change that. Kept for compatibility; ML-DSA or SLH-DSA recipes come when SSH clients and servers support them |

Cryptocurrency recovery phrases (BIP-39) are **not planned**. A leaked site password lets an attacker guess the master password offline, which would expose every wallet derived from it, and a wallet cannot be reset. A 24-word phrase derived from a password has the password's entropy, not 256 bits. If ever added, it needs its own high-entropy profile or an independently generated seed.

## 10. Quantum attacks

Grover's algorithm at most halves the exponent of a generic search. AES-256, KMAC256 and SHA3-256 keep a wide margin, and a random 256-bit recovery secret keeps about 128 bits. A human master password does not gain anything from the suite: a 65-bit password is about a 33-bit quantum search in the idealized count, which ignores the large cost of running Argon2id on a quantum computer. High Security mode is the answer for those who need more, not longer outputs.

## 11. Argon2id settings: choice and measurements

The default is 64 MiB, 3 passes, 4 lanes: RFC 9106's second recommended option (§4). 128 and 256 MiB are explicit choices (`passcloud init --memory`, `ctrl+y` on the new-vault screen). A profile's size is never changed to suit a device, since that would change every password.

Measured on an Apple M5 Pro, one Argon2id run, median of 3 to 5:

| Memory | Native Rust | WebAssembly (Node 22) | Peak linear memory (WebAssembly) |
|---|---|---|---|
| 64 MiB | 57 ms | 80 ms | 65 MiB |
| 128 MiB | 125 ms | 171 ms | 129 MiB |
| 256 MiB | 267 ms | 362 ms | 257 MiB |

An unlock runs Argon2id twice. In headless Chrome a 64 MiB unlock of the web app took 0.2 to 0.8 s.

The lanes are computed one after another (the `argon2` crate's `parallel` feature is off), so a defender pays about four times the wall time an attacker with four cores pays. Turning it on would add `rayon` and would not work in WebAssembly.

**Not measured:** any real iPhone or Android phone, a low-end computer, Firefox or Safari, and the memory limit of an iOS AutoFill extension. The last is why the default is 64 MiB and not 256: a profile made with more might never open inside AutoFill. This has to be checked on a device before autofill is built.

## 12. Shares

A share gives someone chosen fields of chosen records without giving them a key of the vault. It is a new file holding a copy of only those values: nothing else of a record, its history, tags or links is in it, so there is nothing for the recipient's software to hide.

```json
{ "format": "passcloud-share", "version": 1,
  "kdf": { "version": 19, "memoryKiB": 65536, "iterations": 3, "parallelism": 4, "outputBytes": 64, "salt": "<base64, 16 bytes>" },
  "iv": "<base64, 12 bytes>", "ct": "<base64>" }
```

`salt` and `iv` are new random bytes for every share. `kdf` takes the settings of §4 and no others, checked before memory is set aside. Unknown fields are refused.

```
P   = utf8(NFC(passphrase))                              at least 12 characters
dk  = KMAC256(Argon2id(P, S = salt, K empty, m, t = 3, p = 4, T = 64), "", 256, "passcloud.kmac.v1.vault-kek")
key = KMAC256(dk, "", 256, "passcloud.kmac.v1.share")
aad = fields("passcloud.share", u32(1), u32(19), u32(memoryKiB), u32(3), u32(4), u32(64), salt)
ct  = AES-256-GCM(key, iv, plain, aad)
plain = u32(len(json)) || json || zero bytes up to a multiple of 512
```

`dk` is the construction of the vault's `kek` (§5) with the share's own salt; the second KMAC keeps a share key out of every other use.

The passphrase Passcloud makes is six words of the list (about 77 bits), shown once and never stored. A typed one is as strong as it is typed: a share is a target for offline guessing by whoever holds the file.

`json` is:

```json
{ "created": 1766500000000, "expires": 1767104800000,
  "records": [ { "title": "Router", "schema": "password",
                 "fields": [ { "def": { "id": "password", "label": "Password", "type": "password" }, "value": "…" } ] } ] }
```

- `title` is what the sharer chose to call the record.
- `def` is the field's `id`, `label` and `type`, and where the field sets them, its `storage`, `interface`, `display`, `repeated`, unit and limits, `sensitivity` above the type's, and the same of its parts. No help, rules, conditions, choices, formula or link is included.
- `value` is the value itself: a password made from a recipe is made and put in as text, a computed field as its result, and a link as the name of the record, or the one value it borrows, concealed as that value is. Files, hidden fields, fields kept from export and operation-only keys are not offered.
- A field that asks for the master password before it is shown asks for it before it is shared.

`expires`, in milliseconds, is optional. It is inside the encryption, so it cannot be changed without the passphrase, and a reader refuses a share past it. **It is advisory:** anyone with the passphrase can decrypt the file with other software, and what was imported stays. A share cannot be revoked.

A wrong passphrase and a changed file cannot be told apart. Sharing to a recipient's public key, revocable links and emergency access need public-key cryptography or a server, and are not built.
