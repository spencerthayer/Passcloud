# Passcloud v4: product and design spec

Status: phase 1, the Mac app, a first iPhone app and phase 1.5 (the cryptographic architecture) are built, and the web app and extension run on the Rust core. Written 2026-12-02 from a design interview; revised 2026-12-23 for a Rust core, a real CLI, and the Terminal design, and 2026-12-24 to bring the Mac app forward, and 2026-12-25 for the iPhone app, 2026-12-27 for the new cryptographic architecture, which replaces v3 compatibility, and 2026-12-28 to make every graphical app one app, with synced settings, a kept recovery secret and healing of older copies.
The normative cryptography is in [cryptography.md](cryptography.md), the [threat model](threat-model.md) and [recovery and migration](crypto-migration.md) beside it.
Working name stays "Passcloud" until the rebrand decision in [§10](#10-rebrand).

## 1. Product in one paragraph

A password manager that works like 1Password or Codebook (unlock, search, list, copy, autofill) but keeps the Passcloud rule: **secrets are derived, not stored**. The vault stores encrypted *metadata* (titles, sites, usernames, tags, recipes, notes). Each secret is recomputed on the device from the master password, a public derivation profile and its recipe. If a secret cannot be derived (a TOTP seed, a password a site assigned, a card number), the user may store it, and the UI marks it as kept everywhere it appears. It runs as a command, a full-screen terminal app, a web app, a browser extension, and desktop and phone apps, all making the same passwords from one Rust core.

## 2. Decisions

| Topic | Decision |
|---|---|
| Mental model | Hybrid: a vault of items with a prompt that also generates for sites not in the vault. Stored metadata is encrypted with standard crypto; secrets are derived. The user picks per field whether a value is derived or stored. |
| Language | **One Rust core** makes every password and reads and writes every vault. The CLI and terminal app are Rust. The graphical UI is plain TypeScript, HTML and CSS over the core. No UI framework. *(Replaces "one TypeScript/Svelte UI", 2026-12-23.)* |
| Platforms | CLI and terminal app on macOS, Windows, Linux. Web PWA and browser extension with the core as WebAssembly. Tauri 2 apps for macOS, Windows, Linux, iOS, Android with the core compiled in. |
| Mac app or terminal app | Equal choices, for users who prefer either. Same look, same behavior, same vault, and both can be open at once. *(2026-12-24)* |
| Look | **Terminal**, in the style of Charm's Crush: one monospace grid, keyboard-first, driven by a prompt. Reference: `mockups/directions/tui.html`. *(Replaces the Linear/Raycast direction and three-pane layout.)* |
| Item kinds | All: logins, security questions, PINs, throwaway identities, derived keys (SSH, tokens, seeds), and encrypted notes. Items are composed of fields; each field is Derived or Stored. |
| Non-derivable secrets | Allowed, encrypted, visibly flagged as kept, with a warning. |
| Sync | An encrypted export file, plus regular sync to git (pass-style, as in instantCLI), a chosen folder (iCloud Drive, Dropbox, Syncthing), and Google Drive. |
| Git layout | One encrypted file per item with random-ID filenames. The remote learns no site names. The app resolves conflicts per item. |
| Unlock | Always type the master password. In High Security mode the recovery secret is typed once per device and then kept in its secret store, unless the user asks to type it every time *(2026-12-28)*. No key is persisted on any device; the vault stores its data key only encrypted. The CLI has no background agent. Interactive apps lock when idle. |
| Autofill | Full: browser extension (Chrome, Firefox, Safari), iOS and Android system AutoFill, and a desktop global hotkey. |
| Organization | Tags, favorites, filters, multiple vaults. Vaults can share one git repo or use one repo each; the user picks. |
| Migration | Import from 1Password, Bitwarden, and browser CSV as flagged stored secrets, plus a rotation queue that replaces each with a derived password. |
| Health | Local checks only. No network. |
| Compatibility | **v3 compatibility is dropped** *(2026-12-27)*: v3 has no users. v4 derives differently, reads no v3 data, and keeps the old code only in Git history. From the first v4 release, suite `passcloud-kmac-1` is frozen: new features add suites or recipe kinds and never change old outputs. |
| Cryptography | Argon2id, KMAC256, KMACXOF256, AES-256-GCM. No public-key cryptography. Every profile has a random salt. *(2026-12-27)* |
| Security modes | **Standard**: master password and profile. **High Security**: also a random 256-bit recovery secret, never in the vault, a backup or a profile file. *(2026-12-27, 2026-12-28)* |
| Surfaces | Every graphical app (Mac, iPhone, web, extension, later Windows, Linux and Android) looks and behaves the same: one `App`, one painter. The terminal app does the same things drawn as a terminal app. *(2026-12-28)* |
| Settings | Kept in the vault, so they reach every device the vault does. Logins ignore capitals and `www.` is ignored by default; both can be turned off, and saved accounts keep the rule they were saved with. *(2026-12-28)* |
| Argon2id default | 64 MiB, 3 passes, 4 lanes; 128 and 256 MiB by choice. See [cryptography.md §11](cryptography.md#11-argon2id-settings-choice-and-measurements). *(2026-12-27)* |
| Brand | Open to a full rebrand: name and mark. |
| Process | This spec and a phase-1 plan, reviewed before phase 1 is built. |

Non-negotiable: everything v3 does keeps working, though its passwords differ. See [§9](#9-v3-parity-checklist).

## 3. Architecture

```
crates/passcloud-core   profiles, derivation, items, encryption, merge, import/export.
                        No clock, no network, no UI. Compiles natively and to WebAssembly.
        │
        ├─ crates/passcloud-app        what the apps do: keys, search, drafts, dialogs, wording, idle lock
        │       ├─ crates/passcloud-cli      `passcloud`: commands, plus the app painted with Ratatui
        │       ├─ crates/passcloud-desktop  Tauri 2: Mac window, menu bar and file panels, or an iPhone app ──▶ ui/ (TypeScript)
        ├─ crates/passcloud-wasm     `passcloud-app` as WebAssembly, with browser storage ──▶ the same ui/ in the PWA and extension
        └─ UniFFI bindings             planned: small Swift and Kotlin autofill extensions
```

**The core does no I/O of its own by default.** A `Session` takes bytes in and hands files out, so each host chooses where files live: `VaultStore` works over a small `Files` trait, a folder on disk (CLI, Tauri) or browser storage (web, extension), and keeps the device's mirror.

**One app, two painters.** `App` in `passcloud-app` holds all state and takes key presses, clicks and text. The terminal app paints it with Ratatui. `ui/` paints the `Screen` that `App` describes as JSON, and sends back what the user did; it decides nothing. They do not share painting code: drawing the terminal app in a browser would mean rebuilding text selection, phone keyboards, screen reader support and paste. A password is only in a `Screen` while the user has it on show, and copying happens in Rust.

**Frozen vectors.** `crates/passcloud-core/tests/vectors.json` pins keys, normalization, recipes, passwords and a whole vault. `scripts/verify-vectors.ts`, a second implementation written from [cryptography.md](cryptography.md) alone, must agree with it. The web app and extension have no derivation logic of their own.

## 4. Interface

Reference: `mockups/directions/tui.html`. Where this section and the mockup disagree, this section wins.

### 4.1 Terminal app and graphical UI

- **Header.** Pixel wordmark in a pink-to-violet gradient over `╱` hatching. On small windows it becomes one line.
- **Meta line.** Vault name, fingerprint words, and the count of made and kept items.
- **List.** Accounts grouped by first tag, each with its login. Kept items say `kept`; unsaved edits say `edited`.
- **Item.** Title, where the value comes from, the value (hidden by default), then one line per recipe setting.
- **Prompt.** Always at the bottom. Typing filters accounts. Typing a site that isn't saved offers a password for it with the default recipe. Enter copies.
- **Status bar.** `OKAY!` or `ERROR` with one sentence, then the key hints return.
- **Commands** (`ctrl+p`, or `/` in an empty prompt). Every action, filterable, with its key.
- **Lock.** Master password field. The fingerprint words show once the key is ready. If the vault belongs to another master password, it says so and changes nothing.

**Changing a recipe shows a diff**: old settings and password in red, new in green, with "This makes a different password. Change it on the site, then save." The old password stays copyable until the change is saved, and afterwards from history.

**Settings the mockup leaves out but v3 had**, all shown as recipe lines: no repeats, look-alikes apart, change every year, and the year.

**Filters**, typed in the prompt: `#work` for a tag, `is:favorite`, `is:kept`. Later phases add `is:due` and `is:weak`.

| Key | Action |
|---|---|
| `↑` `↓` | Move |
| `enter` | Copy |
| `ctrl+o`, or `r` outside text | Show or hide |
| `tab` | Prompt → list → recipe |
| `←` `→` | Change the selected setting |
| `v` | New version (counter + 1) |
| `ctrl+s` / `u` | Save / undo a recipe change |
| `o` | Copy the old password while a change is unsaved |
| `ctrl+p` | Commands |
| `ctrl+l` | Lock |
| `ctrl+c` | Quit (terminal app only) |

The Mac app takes these too, except `ctrl+c`, and puts every action in the menu bar with Mac shortcuts, which are the ones its hints show: `⌘K` commands, `⇧⌘C` copy, `⌘R` show or hide, `⌘S` save, `⌘N` keep a secret, `⌘F` find, `⌘L` lock. Import and export use the system's file panels. Closing the window quits, and asks first if a recipe change is not saved.

### 4.2 Sizes

| Space | Layout |
|---|---|
| Terminal ≥ 100 columns | List 44 columns, item beside it |
| Terminal 80–99 columns | List 30 columns, item beside it |
| Terminal < 80 columns, or a phone | One pane at a time: list → item, `esc` goes back |
| Terminal under 40 × 12 | "Make this window larger." |
| Extension popup (380 × 600) | One pane, filtered to the current tab's site, with Fill |

The large wordmark needs 80 columns and 30 rows. On touchscreens, rows are two lines tall and key hints become plain buttons.

### 4.3 Visual rules

- **One grid.** One font size. Every width is a whole number of characters and every height a whole number of lines. No icons, cards or rounded panels.
- **Type.** JetBrains Mono in the graphical UI, self-hosted; it keeps `I l 1 | O 0` distinct. The terminal app uses the user's own font.
- **Color carries meaning.** Violet for selection, pink for the cursor and focus, green for success and new, red for errors and old, amber for kept secrets. In a shown password, digits are blue and symbols pink. Meaning is never color alone: there is always a word or sign too.
- **Themes.** Settings offers Passcloud (the original default), VS Code, Solarized, Gruvbox, Nord, DOS / BIOS, and Commodore 64. Every palette has light and dark variants. System follows the device in graphical clients and defaults to dark in the terminal. Palette and variant sync independently with the unlocked vault. `--theme light` and `--theme dark` override the variant for one terminal run without changing the vault. The terminal uses 24-bit color when supported, 256 colors otherwise, and none with `NO_COLOR`.
- **Accessibility** (graphical UI). WCAG 2.2 AA, full keyboard operation, real form controls and roles. Hidden values are announced as hidden. Copying is announced through a live region. Reduced motion is honored.
- **Distinct from Charm.** Before release, the wordmark and palette must move far enough from Crush not to look like a Charm product.

### 4.4 Commands

```
passcloud                            open the terminal app
passcloud init [--high-security] [--memory 64|128|256] [--from <file>]
passcloud profile                    print the derivation profile (no password needed)
passcloud rekey [--memory <MiB>]     new vault key settings, same passwords
passcloud get <site> [login]         copy the password; clears after 30 seconds
passcloud get <site> --print         write it to stdout instead
passcloud list [--json]
passcloud save <site> [login]        save or change a recipe (--title, --tag, recipe options)
passcloud remove <site> [login]
passcloud import <file>              a .passcloud backup of this profile
passcloud export <file>
passcloud fingerprint
```

- Recipe options: `--type`, `--length`, `--counter`, `--year`, and `--yearly`, `--letters`, `--digits`, `--symbols`, `--extended`, `--repeats`, `--adjacent-lookalikes`, each `on` or `off`, so a saved recipe can be changed in both directions.
- `get` uses the saved recipe when there is one. Otherwise it uses the default recipe and says so on stderr. If a site has several logins and none was given, it lists them and exits 1.
- `get` works for a site that is not saved. Every command needs a vault, because passwords need its profile.
- `--recovery-secret-file <file>` supplies a High Security vault's secret; without it, it is asked for, or read from the second line of standard input.
- The master password is typed at a hidden prompt on the terminal, even when stdout is piped. Scripts can pass it with `--master-stdin`. It is never accepted as an argument or environment variable, because both leak to other processes.
- Exit codes: 0 success, 1 a problem the user can fix, 2 wrong usage.

## 5. Data model

Rust types in `passcloud-core`, serialized as camelCase JSON.

```rust
struct Item {
    id: ItemId,                 // 128-bit random, base32, also the filename
    template: Template,         // login, pin, note, securityQuestions, identity, sshKey, token, seed, card, custom
    title: String,
    site: Option<String>,       // normalized as in cryptography.md §6.2
    tags: Vec<String>,          // the first tag is the group in the list
    favorite: bool,
    fields: Vec<Field>,
    created: Hlc,               // hybrid logical clock "wallMs:counter:writer", for merge order
    updated: Hlc,
    history: Vec<ItemRevision>, // previous field sets, capped at 20
    deleted: bool,              // tombstone: title, fields and history are erased
    purged: Option<Hlc>,        // last deletion; versions from before it never come back
}

struct Field {
    id: String,
    label: String,
    kind: FieldKind,            // text, url, username, email, password, pin, words, answer, sshKey, token, seed, totp, note, number
    value: FieldValue,
}

enum FieldValue {
    Stored { text: String, secret: bool },  // secret = shown as "kept"
    Derived { recipe: Recipe },
}
```

A field is either stored or derived, never both, so the type system rules out a derived field that also carries a saved value. Unknown fields in a file written by a newer version are preserved when an older version saves it.

A derived field's recipe is **self-contained**: it snapshots the `site` and `login` it derives from. Renaming an item or editing its username field never silently changes a password. When they diverge, the UI shows "Made for github.com, spencer" and offers to re-bind, which counts as a recipe change and needs confirmation.

### 5.1 Recipes

`Recipe` is an enum: `Site`, later `Answer`, `Identity`, `Token`, `Key`. Each new kind has its own encoding and KMAC customization strings ([cryptography.md §9](cryptography.md#9-planned-recipe-kinds)) and frozen vectors before it ships.

- **`Site`** is `{profile, site, login, counter, type, length, yearly, unique, alpha, numeric, separateLookalikes, special, extended, year?}`. Types: password, PIN, username, phrase, pronounceable, diceware.
- **`answer`**: security-question answers. The question text is stored; the answer is derived.
- **`identity`**: throwaway username, email local part, birthday and postal code for sign-ups.
- **`token`**: hex, base32 or base64url; 128, 256 (default) or 512 bits.
- **`sshKey`**: Ed25519 from a derived seed, in OpenSSH formats. Ed25519 is **not post-quantum**, and the UI says so. ML-DSA or SLH-DSA follow when SSH tooling supports them.
- **No BIP-39 seeds.** Removed from the roadmap ([why](cryptography.md#9-planned-recipe-kinds)).

### 5.2 Stored secrets

Stored values are encrypted like all other item data. They are flagged because they break the "nothing to steal" property and because they need a backup: a derived password can be made again from memory, a kept one cannot. The word `kept` appears on the list row and the field, `is:kept` lists them, and they count against the health score. TOTP fields store the seed and show the live 6-digit code with its seconds left.

## 6. Cryptography and storage format

Specified in [cryptography.md](cryptography.md). In short:

```
Master password ─┬─ Argon2id(profile salt) ─ generation root ─ KMAC256 / KMACXOF256 ─ passwords, fingerprint
                 └─ Argon2id(vault salt)   ─ KEK ─ unwraps a random data key ─ per-write keys ─ AES-256-GCM items
```

- A **profile** (suite, mode, Argon2id settings, salt) is public and immutable. It is in `vault.json`, in every backup, and can be exported on its own.
- A **vault** is a folder with `vault.json` and `items/<itemId>.pc`. It is made, with its profile, before the first password, not at the first save.
- The vault key settings can change (`passcloud rekey`) without changing any password.
- **Writes** go to a temporary file and are renamed into place, under an advisory lock on the vault folder, so the CLI and the terminal app can run at the same time. On macOS and Linux the folder is `0700` and files are `0600`. An open app looks at the folder twice a second and takes in what others wrote, keeping its own unsaved changes.

### 6.1 Merge rules

Each item merges independently, with last writer wins by `updated` HLC. The losing version is appended to `history`, so no edit is silently lost. Deletions are tombstones; none is removed yet. When two devices change the same item, the conflict log (phase 4) lists it with "keep mine / keep theirs".

## 7. Sync

Sync moves opaque files; merging happens in the core.

| Backend | CLI and terminal app | Web PWA | Extension | Tauri desktop | Tauri mobile |
|---|---|---|---|---|---|
| Local | ✓ folder | ✓ IndexedDB | ✓ IndexedDB | ✓ folder | ✓ folder |
| Export / import `.passcloud` | ✓ | ✓ | ✓ | ✓ | ✓ |
| Folder (iCloud Drive, Dropbox, Syncthing) | ✓ | Chromium only (File System Access) | – | ✓ | iOS Files / Android SAF |
| Git | ✓ system git | – (git servers send no CORS headers) | – | ✓ system git | ✓ Rust git library, chosen in phase 5 |
| Google Drive (`drive.file` scope, OAuth PKCE) | – | ✓ | ✓ | ✓ | ✓ |

**Release gate.** No backend ships until it meets the [synchronization requirements](threat-model.md#requirements-for-synchronization-backends): rollback checkpoints, tombstone retention, authenticated settings changes and a plain statement about history. Deleting a file does not remove it from Git history.

**Git specifics.** The repo holds one or more vault folders. Commit messages are generic (`sync`), and the commit author is configurable (default `passcloud <noreply>`). Multiple vaults go either in subfolders of one repo or one repo each; the user picks per vault. The CLI syncs on `passcloud sync`; apps pull on unlock, then every 5 minutes while unlocked and on change (debounced 10s), and push after a local commit. Merge happens at the item level, never with textual git merges of ciphertext.

**Credentials.** System git uses the user's own SSH keys or credential helper. Git tokens and Google refresh tokens held by apps are stored secrets of the device: they live in a device-local item encrypted under the vault key, are decrypted only while unlocked, and are never synced.

**Network policy.** The web build's CSP stays `connect-src 'self'` unless the user enables Google Drive, which requires a build or host that allows `https://www.googleapis.com` and `https://oauth2.googleapis.com`. Generating and unlocking never touch the network. The CLI makes no network calls except through `git` in `sync`.

## 8. Platforms, security hygiene, autofill

- **CLI and terminal app.** One binary per platform. Copying goes through a short-lived helper process, because on Linux the copying program must stay alive to own the clipboard, and because a finished command could not clear it later. The helper gets the secret through a pipe, never as an argument.
- **Web and extension.** The core as WebAssembly in a Web Worker, under the existing CSP (`'wasm-unsafe-eval'`).
- **Tauri 2** wraps the same UI and calls the core natively. Extras: a global shortcut that opens a quick prompt window, screenshot blocking on phones (`FLAG_SECURE`, iOS app-switcher blur), folder and git access.
- **Browser extension** (Chrome and Firefox MV3, Safari via the Web Extension converter): the one-pane layout, filtered by the tab's site, with Fill for username and password. Permissions stay `activeTab` + `scripting`.
- **OS autofill.** An iOS Credential Provider extension and an Android AutofillService in Swift and Kotlin, calling the core through UniFFI. They unlock with the master password inside the extension. iOS limits extension memory, so 64 MiB Argon2id (run twice) must be measured on a real device before autofill is designed; a profile with more may not open there.
- **Session.** The key lives only in memory. Interactive apps default to locking after 15 minutes idle; the timer and the macOS device-event switch are independent synced vault settings. On macOS, the timer counts activity across the device. The shortest enabled timeout or any enabled device event locks all open vaults. On a phone, time in other apps counts and is checked on return; the iPhone app hides its screen while it is not in front so the app switcher's picture is blank. Locking wipes the key and drops decrypted items. Rust buffers are zeroed; copies held by browser text fields and JavaScript strings cannot be.
- **Clipboard.** Cleared after 30 seconds, only if it still holds the copied value. Native apps mark it as concealed so clipboard history tools skip it. iOS does the clearing itself, and keeps it off other devices.
- **Logs and crashes.** Secret types print as `[hidden]`. The terminal is restored after a crash.

## 9. v3 parity checklist

What v3 did, v4 does; only the derivation and the files differ.

**Core, CLI, terminal app, Mac and iPhone apps:**

- [x] All six types: Password (8, 12, 16, 24, 32, 64), PIN (4, 6, 8), Username, Phrase, Pronounceable, Diceware (4–8)
- [x] Counter, yearly rotation, and year override
- [x] Character options: letters, digits, symbols, extended, no repeats, keep look-alikes apart
- [x] Site normalization (`https://www.GitHub.com/login` → `github.com`) and case-insensitive logins
- [x] Fingerprint words
- [x] Show/hide, and copy with a 30-second clipboard clear
- [x] Saved site settings: items, with no password stored
- [x] Encrypted export/import
- [x] Never overwrite data made with a different master password

**Web app and extension:**

- [x] All of the above, on the Rust core
- [x] Set up with a new profile or a file; High Security; recovery profile export
- [x] Explicit discard for a vault from another master password
- [x] Extension Fill (unchanged; not exercised in the automated checks)
- [x] `ui/` and `App` shared with the Mac app, replacing the separate web screens
- [ ] Visual check of the new screens at 320, 390, 768, 1280 and 1920 in both themes

## 10. Rebrand

Pick one (trademark and domain checks are still to do):

| Name | Idea |
|---|---|
| **Derive** | Passwords are derived, not kept |
| **Unvault** | The vault that doesn't hold your secrets |
| **Keyless** | Nothing to steal |
| **Recall** | You recompute rather than retrieve |
| **Formula** | Same inputs, same password, anywhere |
| **Echo** | Type the same, get the same back |
| **Nullvault** | Zero stored secrets |
| **Passcloud** (keep) | Existing users and repo |

The name is also the command people type, so short names have an edge, and the choice must be checked against existing commands and package names. Until then, the display name lives in one constant per front end. Strings inside derivation and file formats (`passcloud-kmac-1`, `passcloud.kmac.v1.…`) never change, whatever the name.

## 11. Phases

| Phase | Scope | Exit criteria |
|---|---|---|
| **1. Rust core and terminal** (done) | Core, items, merge, folder store, `.passcloud` export/import, the `passcloud` commands, the terminal app | Runs on macOS; CI passes on Windows and Linux |
| **Mac app** (brought forward from phase 4) | `passcloud-app` split out of the terminal app; the Tauri shell; the Terminal design in plain TypeScript (`ui/`). Before a public download: a Developer ID signature, notarization, and an Intel build | Same accounts and passwords as the terminal app with both open; built in CI |
| **iPhone app** (brought forward from phase 5) | `phone.rs` beside the desktop shell, and a touch layout in `ui/`; backups through the share sheet and Files. Before TestFlight: a developer team, and the export compliance answer, since the app brings its own AES | Backups go both ways between a Mac and a phone with the same passwords; compiled in CI |
| **1.5A Suites and profiles** (done) | `passcloud-kmac-1`, immutable derivation profiles, profile files | Unknown suites and settings refused |
| **1.5B Derivation** (done) | KMAC256 and KMACXOF256 keys and streams; uniform password sampling | NIST vectors pass |
| **1.5C Vault format** (done) | Wrapped random data key, per-write item keys, authenticated header | Tamper, swap and replay tests |
| **1.5D Recovery** (done) | Standard and High Security modes, restore, rekey. No v3 migration: nothing to migrate | Recovery secret cannot be bypassed |
| **1.5E Evidence** (done, except review) | Frozen vectors and a second implementation, property and fuzz tests, threat model | **Open: independent cryptographic review and real-device measurements, before any release** |
| **2. Web and extension** (built) | The core as WebAssembly; `App` and `ui/` from the Mac app; onboarding, settings and import screens; rebuilt popup | Phase 2 parity list green; visual check at 320, 390, 768, 1280 and 1920 in both themes |
| **3. Item kinds and health** | answer, identity, SSH key and token recipes with frozen vectors; TOTP; health and filters; importers (1Password `.1pux`/CSV, Bitwarden JSON, Chrome/Safari CSV); rotation queue using `/.well-known/change-password` | New vectors pinned; import fixtures round-trip |
| **4. Desktop and sync** | The desktop app on Windows and Linux; folder and git sync, in the CLI too; multiple vaults; conflict log; global hotkey | Two-device sync test through a bare git repo and through a folder |
| **5. Mobile and autofill** | Tauri on Android; Google Drive sync; iOS and Android autofill; Firefox and Safari extensions | Autofill on a real device; memory measured |
| **Brand rollout** | Name, mark, icons, store and package listings | Gate: name chosen, and look distinct from Charm. Before the first public v4 release |

## Wider requirements

`docs/requirements/data-architecture.md` and `docs/requirements/quick-access.md` are part of the product. Built as of 2026-12-28: the data model and schema builder, record templates, organization and layouts, search and ranking, the quick-access window, one-time codes, attachments, the security dashboard, import and export, multiple vaults, folder and git sync, sharing of chosen fields, browser autofill, the CLI, SSH agent, MCP server and `pass` adapter. §5 and the phases above are the older, smaller plan.

Not built:

| Item | Why |
|---|---|
| Passkeys; AutoFill in iOS, Android and other apps | Needs the platforms' credential provider programs and signing; there is no Android app |
| Recipient sharing, emergency access, inheritance, link sharing | Needs public-key cryptography or a server: a design decision first |
| Hosted or self-hosted sync server, WebDAV, S3 | Only folder and git transports exist |
| Plugins and extensions (§15), workspaces, per-view display templates | Not designed |
| Breach checks | Needs a network service: a privacy decision first |
| Auto-typing action sequences | Needs macOS Accessibility permission; sequences are stored only |
| Biometric unlock, lock with the OS session, screen-capture protection | Not designed |
| Camera, scanner, drawing, signature, OCR and media capture | These field types hold uploaded files or text |
| Credential Exchange import; encrypted JSON and template package export | Not written |
| Field-by-field sync conflicts | The newer edit wins and the older one goes to history |
| Performance targets (quick-access §26) | Not measured |

## 12. Open questions

1. Rebrand name (see §10).
2. Should the CLI get an optional unlock agent, so several commands in a row need the master password once? Currently no: it would keep the key in a background process.
3. Should the git backend also allow readable paths for users who want `pass`-style grep? Currently no.
4. Should the web app also lock when the tab is hidden?
5. ~~Should the derived `seed` kind ship at all?~~ No (2026-12-27).
6. ~~Should a device be allowed to keep the High Security recovery secret?~~ Yes, by default, with a setting to ask every time (2026-12-28).
7. Should reading the kept recovery secret need Touch ID or Face ID? Currently the device login is enough.
