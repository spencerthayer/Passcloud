# What is Passcloud?

For most people, passwords are a real problem. Remembering passwords is a pain and using the same password everywhere will eventually lead to disaster. Traditional password managers solve this with random passwords kept in a database, which then becomes the thing to protect.

Passcloud _never stores your passwords_. It derives each one, on your device, from your master password, your **profile** and a few details about the site. Enter the same things on any device and you get the same password. There is no account, no server, and no network connection involved in generating a password.

Passwords for different sites are derived separately, and one does not reveal another directly. But a site that leaks your password, to someone who also has your profile, lets them **guess your master password offline**, and with it every password. Argon2id makes each guess expensive; it cannot make a weak master password strong.

## How it works (v4)

1. **Profile.** Made once: a random salt and the key settings. It is not secret, but without it your passwords cannot be made again. Every backup holds it, and you can export it on its own.
2. **Root key.** `Argon2id(master password, profile salt)`, 64 MiB and 3 passes by default. Deliberately slow, so guessing is expensive.
3. **Site key.** `KMAC256(root key, type, site, login, counter, year, options)`. The site is normalized (`https://www.GitHub.com/login` → `github.com`) and the login is trimmed and lowercased, so small typing differences don't change the password.
4. **Characters.** A KMACXOF256 stream turns into characters by unbiased sampling. Character passwords contain at least one character from every enabled set, and every password that satisfies your settings is equally likely.

Your saved accounts are encrypted with AES-256-GCM under a random key, which is itself locked by a second, separate Argon2id run. The details, enough to reimplement it, are in [docs/cryptography.md](docs/cryptography.md); what it does and does not protect against is in [docs/threat-model.md](docs/threat-model.md). **Passcloud has not had an independent security audit.**

### Two security modes

| Mode | To get your passwords you need |
|---|---|
| **Standard** | master password and profile |
| **High Security** | master password, profile and a 256-bit **recovery secret** that Passcloud makes and shows once |

High Security protects you even if your master password is weak or guessed. You type the secret once on each device, which then keeps it in its own secret store (Keychain, Credential Manager, Secret Service or browser storage); turn on *Ask for the recovery secret every time* to keep it nowhere. Lose your written copy and every device and everything is gone: there is no reset. What this does and does not protect against is in the [threat model](docs/threat-model.md#stolen-device).

**Use a long, unique master password**, such as five or more diceware words rolled with real dice. Don't use Passcloud's own Diceware type for this: its words come from your master password, so they can't protect it.

After unlocking, Passcloud shows two **fingerprint words** made from your keys, picked from the same EFF wordlist as the Diceware type. The same master password and profile always show the same two words. Learn yours: if they look different, something was mistyped. About 26 bits is plenty to catch a typo and nowhere near enough to prove anything; they also help someone guessing your password, so don't post them.

[Recovery and migration](docs/crypto-migration.md) says what to back up and what to do when something is lost. Passcloud 4 does not read anything from version 3, and makes different passwords.

## For Any Purpose

| Type | Output |
|---|---|
| Password | 8–64 characters from the sets you enable: letters, digits, symbols, extended characters. Options: no repeated characters; keep look-alikes apart, so no two of `_ i I l L 1 \| o O 0` ever sit side by side |
| PIN | 4, 6, or 8 digits |
| Username | 12–16 lowercase letters and digits, starting with a letter |
| Phrase | 4–8 pronounceable pseudo-words, as a sentence |
| Pronounceable | Two capitalized pseudo-words joined by one space, 16 characters total, e.g. `Stoustee Roozose` (about 48 bits) |
| Diceware words | 4–8 words from the [EFF large wordlist](https://www.eff.org/dice), repeatable (see below) |

Length in characters is not secrecy: no password is stronger than your master password (and recovery secret).

Pronounceable words alternate consonant and vowel sounds (`tr`, `ch`, `ea`, `ou`, …) so they're easy to say and type. That costs strength: at about 48 bits, the Pronounceable type is far stronger than an 8-letter word, but weaker than a 16-character Password (about 100 bits) or 6 diceware words (about 77 bits).

The **counter** gives you a new password for the same site (for example after a breach). **Change every year** mixes the year into the password, so it changes each January; set the year field back to get last year's password.

### Diceware words are repeatable

Classic diceware picks each word by rolling five physical dice, so every roll is new and can never be reproduced. **Passcloud's Diceware type does not roll dice.** It uses the same 7,776-word EFF list, but picks the words from your root key and the site's settings (site, login, counter, year, length), exactly like every other type. Enter the same details on any device and you get the same words; change any of them and you get different ones. Each word still carries about 12.9 bits, so 6 words are about 77 bits.

## Saved Sites and Backups

Passcloud remembers each site's settings (login, type, length, counter, options) when you save them. It never saves derived passwords or your master password. What is saved is encrypted, and stays on the device.

To set up another device, choose *I already use Passcloud* on its first screen and give it a backup or your recovery profile. After that, **Export backup** and **Import backup** move changes between them. A backup is encrypted, so it can live in iCloud Drive, Dropbox or on a USB stick, but someone who has it can try passwords against it.

## Records, not just passwords

Besides site passwords, a vault keeps records: logins, cards, identities, servers, licences, passports, medical notes and more, from about a hundred built-in **templates**. A template is only the starting shape of a record. You can add fields to one record, or build your own collection with your own fields, and share its definition without sharing any record. Records can link to each other, sit in folders, carry tags, and be pinned, archived or put in the trash. Earlier versions are kept.

See the [built-in record templates](docs/record-types.md) for all record types and their fields, and the [field type reference](docs/field-types.md) for entry formats, validation, editor behavior, and sensitivity.

### Search

Type to find. Search looks at titles, other names, websites, tags, field names and values that are not secret; it never reads a secret value. A word after a name asks for one thing, such as `github otp`, and filters narrow it, such as `type:server`, `tag:work`, `expires:30d`, `has:attachment` or `risk:>=4`.

### Views

A search can be saved as a view, also called a smart folder, and listed with the folders. A view can be a list, a table with the columns you choose, a gallery, a board with a column for each choice of a field (moving a card changes the field), a calendar of expiry, renewal and rotation dates, a tree of folders, a timeline of changes, a graph of which records link to which, or a list of coordinates. Passcloud draws no map and asks no map service. Tags can have colors.

### Looking closely, and sharing

A password or field can be shown in large type with the place of each character, or as a QR code or barcode made on your device. A field of your own can be shown as a strength meter, a chart or what changed since its last version, and two versions of a record can be compared.

*Share* makes a separate file holding only the fields you tick, locked with a passphrase that is shown once. Send the file and the passphrase by different routes. Whoever has both can add those records to their own vault with *Import*. A share can be given an expiry, which Passcloud honors but cannot enforce against other software. Attached files are not shared.

### Security dashboard

*commands → Security dashboard* lists what needs attention, worst first: weak, reused and old passwords, missing two-factor codes, things that expire, duplicates, broken links and more. You can dismiss a finding, and set the thresholds under *Security policy*. It works on your device only.

### Import and export

*New record → Import 1Password JSON* lets you paste one 1Password item. Preview it, then choose *Import 1 record* to save it. For attachments, use a 1PUX file instead.

*commands → Import* reads files from 1Password, LastPass, Bitwarden, KeePass, Apple, Chrome, Firefox, Dashlane, Proton Pass, Enpass, `pass`, other CSV and JSON files, SSH keys and certificates, and shows what it found before saving anything. *Export a backup* writes everything, encrypted. *Export as…* writes a KeePass file, JSON, CSV, an SSH config and others, after warning you when the file is not encrypted.

### Attachments

File fields take files from your computer's file panel, the browser or the iPhone's file picker. Each file is encrypted on its own, at most 32 MB, 256 MB in all. You can save a copy out, replace a file or remove it. Pictures are shown in the record, and a file whose content is not on this device is said to be missing. Backups include attachments. In the web app and extension the vault lives in the browser's storage, which holds only a few megabytes, so keep large files elsewhere.

### Quick access

On the Mac, `⌃⌥⇧Space` (MEH + Space) opens Quick Access over the current app while Passcloud is running. Unlock if asked. Type to search, move with ↑/↓ and press Enter for the default action (usually copy password). Tab lists other actions.

Click a record or press → at the end of the search box to browse its fields. Type a field name or use ↑/↓, then press Enter to copy and dismiss Quick Access. Shift+Tab opens the folder list. Search by name or path, then press Enter to search within that folder and its subfolders. Esc backs out of a list, goes up one folder or closes Quick Access at the root.

Records for the app in front rank first. `⌘N` makes a new login right there. Change or turn off the global shortcut under *Settings → Quick access from any app*. Change record shortcuts under *Settings → Keyboard shortcuts*, including sequences such as `ctrl+k p`. Both are kept on this device. The palette also builds for Windows and Linux, where it does not know which program is in front.

### Several vaults

*commands → Vaults* makes another vault with its own master password. Unlocked vaults are searched together, and one Lock closes them all.

### Keeping devices in step

*commands → Sync* merges what iCloud Drive, Dropbox or Syncthing left in a vault folder, and can sync a vault through a git repository on a computer. The web app, extension and iPhone cannot sync; use an encrypted backup. See [docs/sync.md](docs/sync.md).

## Settings

*commands → Settings*, or `passcloud settings`:

| Setting | Default | What it does |
|---|---|---|
| Logins ignore capitals | on | `Spencer` and `spencer` make one password |
| Ignore `www.` in site names | on | `www.github.com` and `github.com` are one site |
| Ask for the recovery secret every time | off | High Security only |

In the app, **Auto-lock when idle** offers 1 minute to 8 hours or **Never** (default: 15 minutes). On macOS, **Lock when device locks or sleeps** is a separate switch; it also covers the screen saver and user switching. **System events only** selects that switch with no idle timer. On clients that cannot watch system events, that combination falls back to a 15-minute idle timer. Quitting or restarting Passcloud still locks it.

Settings are kept in the vault, so backups, imports and the recovery profile carry them to every device. Each saved account records the rule it was saved with: changing a setting never changes a saved password.

## Limits

- Changing your master password changes every password. There is no way to rotate it gradually.
- Copy clears the clipboard after 30 seconds, but only while Passcloud stays open. Browsers refuse clipboard writes from closed or unfocused pages.
- The Mac, iPhone and terminal apps notice an older copy of the vault put back in place and keep the newer changes. The web app and extension cannot, and neither can a device that never saw the newer ones.

## One app

The Mac app, the iPhone app, the web app and the browser extension are one app: the same screens, built from the same code. The terminal app does the same things, drawn for a terminal. The Mac and terminal apps share one vault; you can have both open, and what you save in one shows up in the other.

The first screen asks whether you are new or already use Passcloud, so that a second device does not end up with a second set of passwords. A new vault asks how to protect it and for a master password of at least 12 characters, then asks you to save your recovery profile.

## Mac App

There is no ready-made download yet, so you build it with [Rust](https://rustup.rs) and Node:

```sh
npm install
npm run app
```

Then drag `target/release/bundle/macos/Passcloud.app` to your Applications folder. It needs macOS 14.5 or later, and is built for the kind of Mac you build it on.

Type to find an account, or type any site to make its password, then press Enter to copy it. `⌘K` lists everything else, the menu bar has the shortcuts, and everything can be clicked. It locks itself after five minutes without use.

Besides site passwords it keeps records of many kinds, such as servers, cards, passports and software licences, and of collections you define yourself. `⌘N` (*new*) starts one. You can give a record extra fields, link it to other records, file it in folders, tag, pin and archive it, save a search as a list or table view, and bring back an earlier version. Deleting moves a record to the trash. *Commands → Collections and templates* builds your own kinds and shares their definitions, never your records. The web app, the extension and the iPhone app do the same.

Everything under [Command Line](#command-line) about bringing your saved sites over, keeping secrets, where things are and the clipboard is true of the Mac app too.

## iPhone App

The same app again, laid out for a finger. It finds, makes, copies, shows and changes passwords and records, keeps secrets and takes attachments. It can't fill passwords into Safari or other apps yet, so you copy and paste, and it has no quick-access window.

There is no download yet. You build it with Xcode, [Rust](https://rustup.rs), Node and [XcodeGen](https://github.com/yonaskolb/XcodeGen), for iOS 17.5 or later:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
npm install

# In a simulator
xcrun simctl boot "iPhone 17" && open -a Simulator
npm run ios:sim

# On your iPhone
APPLE_DEVELOPMENT_TEAM=<your team ID> npm run ios:run -- "<your iPhone's name>"
```

An iPhone only runs apps signed by an Apple developer team, so the build stops if you don't name one.

- **Your accounts.** Nothing syncs yet. Export a backup on your Mac, get the file to your phone with AirDrop or iCloud Drive, and on the phone's first screen choose *I already use Passcloud*: that gives the phone your profile, so it makes the same passwords. Later, *commands → Import a backup* merges a newer one, and *Export a backup* goes the other way. A phone set up with *I'm new to Passcloud* instead has a different profile and cannot take in your Mac's backups.
- **Clipboard.** iOS clears a copied password after 30 seconds, and doesn't share it with your other devices.
- **Leaving the app.** Passcloud covers its screen in the app switcher and hides temporarily revealed values when you return. Saved **Always show** settings still apply when the record is open and the vault is unlocked. The idle timer counts time spent in other apps. Choose how long to stay unlocked in Settings; the default is 15 minutes.

## Command Line

`passcloud` makes the same passwords in a terminal, on macOS, Windows and Linux. It is new and has no ready-made downloads yet, so you build it with [Rust](https://rustup.rs):

```sh
cargo install --locked --path crates/passcloud-cli
```

Run `passcloud` alone for the full-screen app. Type to find an account, or type any site to make its password, then press Enter to copy it. `ctrl+p` lists everything else. It locks itself after five minutes without use.

It does what the other apps do, drawn in text. Files are attached, imported and exported by path (dropping a file on most terminals types its path), QR codes are drawn in block characters and need a window large enough to hold them, and pictures are saved rather than shown. The `alt+` shortcuts need the terminal to send Alt (on a Mac, set Option to act as Meta), and `shift+enter` needs a terminal that can tell it from Enter; `alt+enter` does the same.

The command line can also give [AI agents](docs/integrations.md) the use of a secret without showing it to them (`passcloud mcp`), keep the [steps that sign in somewhere](docs/integrations.md#action-sequences), and read and import [`pass` stores](docs/integrations.md#pass-stores).

Or use one command at a time:

```sh
passcloud init                             # once: a new profile and vault
passcloud init --high-security             # or with a recovery secret
passcloud init --from backup.passcloud     # or the passwords you already have
passcloud profile > passcloud-profile.json # keep this with your backups
passcloud get github.com spencer           # copy a password
passcloud get github.com --print           # write it out instead
passcloud save github.com spencer          # remember how it is made
passcloud save github.com --counter 2      # move to a new password
passcloud list
passcloud export backup.passcloud
passcloud rekey --memory 128               # new vault key; passwords unchanged
passcloud settings                         # list; then e.g. `settings ignore-www off`
passcloud fingerprint
```

`passcloud get --help` lists the recipe options. Every command asks for your master password. A script can send it as the first line of standard input with `--master-stdin`; there is no option to pass it as an argument, because other programs can read those. A High Security vault asks for the recovery secret the first time, or reads it from `--recovery-secret-file` or the second line of standard input, and keeps it in the system's secret store. `PASSCLOUD_NO_KEYCHAIN=1` turns that off.

**Keep a secret.** For a password someone else chose, such as a Wi-Fi password, use *Keep a secret* in any of the apps. Unlike the others it can't be made again from your master password, so export a backup.

**Where things are.** The vault is a folder with `vault.json` and one encrypted file per account, named at random: `~/Library/Application Support/passcloud/default` on macOS, `~/.local/share/passcloud/default` on Linux, and `%APPDATA%\passcloud\data\default` on Windows. `--vault-dir` picks another folder, such as one a sync service keeps; [`passcloud sync`](docs/sync.md) also syncs a vault through git. A second, encrypted copy is kept in the system's local data folder (`PASSCLOUD_STATE_DIR` moves it), so that a sync tool putting back old files loses nothing.

**Clipboard.** A copied password is cleared after 30 seconds, even if you have closed Passcloud, unless you copied something else since. Clipboard history is asked to skip it. Without a clipboard, for example over SSH, use `--print`.

## Browser Extension

The extension opens Passcloud in a popup, searches for the current tab's site, and fills the page when you ask (press Enter on a login, card or identity, or *commands → Fill into the page*). It knows a field by what it is for: username, current and new password, one-time code, name, address, telephone, birth date and card details. A field of your own can name the form field it goes into. If you have a new password version that isn't saved yet, a change-password form gets the old one and the new one.

Each website of a record says where it may be filled: that host only (the usual), any subdomain, that origin, that exact address, under that path, or never. On a page that doesn't match, Passcloud asks before filling, and a record saved with `https` is not filled into an `http` page without asking. Card security codes ask for your master password first.

It requests only `activeTab` and `scripting`: it can read a tab and fill a field only when you click the toolbar button, and it never runs on pages in the background.

```sh
npm run build:ext
```

Then load `dist-ext/` as an unpacked extension (Chrome or Edge: `chrome://extensions` → Developer mode → Load unpacked). The extension keeps its own saved sites; move them with export and import.

## Run Your Own Passcloud

You shouldn't implicitly trust any hosted copy of Passcloud, including the official one. It's a static site, so hosting your own on Cloudflare is free and takes a few minutes:

```sh
rustup target add wasm32-unknown-unknown
npm install
npx wrangler login
npm run deploy
```

Building needs [Rust](https://rustup.rs): the web app runs the same core as the other apps, compiled to WebAssembly. This builds the app and deploys it as Cloudflare Workers static assets. No Worker code runs; `public/_headers` sets a strict Content Security Policy. Once loaded, Passcloud works offline and can be installed as an app from the browser menu.

### Development

```sh
npm run dev       # local dev server
npm test          # the built wasm, against the frozen vectors
npm run check     # TypeScript
npm run verify-vectors  # a second implementation of docs/cryptography.md

npm run app:dev   # the Mac app
npm run ios:sim   # the iPhone app, in the open simulator

cargo test        # the Rust core, what the apps do, and the commands
cargo clippy --all-targets -- -D warnings
```

`crates/passcloud-core/tests/vectors.json` pins every output. If a change makes it fail, it changes users' passwords. All cryptography is in `crates/passcloud-core`; the web app and extension call it through `crates/passcloud-wasm` and have none of their own. Parsers of untrusted files are fuzzed with `cargo +nightly fuzz run header|import|item|text` (`cargo install cargo-fuzz`). Where the design is going is in [docs/v4-spec.md](docs/v4-spec.md).

# Licensing Information

Passcloud is free software (GPLv3). You can read the code on [GitHub](https://github.com/spencerthayer/Passcloud) and send feedback, file issues, or contribute there.

The diceware and fingerprint words come from the EFF large wordlist by the Electronic Frontier Foundation, licensed [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/).

The interface is set in [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL Open Font License), which keeps look-alike characters such as `l`, `1`, `I`, `O` and `0` distinct. It is bundled so the app works offline.

## Terms of Service

These terms are made available under a [Creative Commons Attribution-ShareAlike license](http://creativecommons.org/licenses/by-sa/3.0/).

The user acknowledges and agrees that Passcloud neither makes any representations or warranties with respect to Passcloud products and services nor assumes any liability with respect to its use.

## Privacy Policy

Passcloud collects nothing. It has no server-side component, no analytics, and no accounts. Everything you type stays on your device. Your vault is encrypted, in a folder or in your browser's storage, and in any backup files you export yourself.

# Version Information

- v4.0.0 (unreleased) - **Breaking: every password changes, and nothing from v3 can be read.** See [recovery and migration](docs/crypto-migration.md).
 - Every user has a random derivation profile; the fixed salt is gone.
 - KMAC256 and KMACXOF256 replace HMAC-SHA256.
 - High Security mode with a 256-bit recovery secret.
 - Vaults lock a random data key with a separate Argon2id run.
 - Character passwords are drawn evenly from all that satisfy the settings.
 - One Rust core for the web app, extension, command line, Mac and iPhone apps.
- v3.0.0 - Rewrite. **Breaking: every password changes.** Generate your v2 passwords with the previous release, then rotate them on each site.
 - Argon2id master key and HMAC-SHA256 site keys replace the Chance.js Mersenne Twister, which reduced all inputs to a 32-bit seed.
 - Firebase sync removed; encrypted export/import backups replace it.
 - Master-password fingerprint words, site normalization, guaranteed character classes, clipboard auto-clear.
 - TypeScript progressive web app deployed on Cloudflare; jQuery, Materialize, CryptoJS, Cordova, and Heroku removed.
 - Browser extension.
 - Pronounceable type: 16 characters, two words and one space.
 - Fixed: the master password, generated passwords, and encryption key were logged to the browser console; the sync key was kept unencrypted in local storage.
- v2.0.3 - General fixes.
- v2.0.2 - Updates to the Material CSS interface.
- v2.0.1 - Changes to an error in the password creation.
- v2.0.0 - Major upgrades:
 - Implementation of the Mersenne Twister PRNG algorithm.
 - UI/UX changes using Material design methods.
 - Added new passwords types.
 - Added several new password customizations.
 - Firebase database syncing.
- v1.9 - Fixes
- v1.8 - UI updates. Abandoning mobile development.
- v1.7 - Attempt to integrate to Android.
- v1.6 - Attempt to integrate to IOS.
- v1.5 - Changes to get ready for mobile production.
- v1.4 - Changes to the UI, abandoning "Web2.0" look.
- v1.3 - Improvements to the PRNG but considering moving to Mersenne Twister.
- v1.2 - XKCD passwords are a thing!
- v1.1 - PINS! Now all of my debit cards are secure!
- v1.0 - NO MORE PHP! All client-side javascript.
- v0.9 - Almost all PHP has been removed.
- v0.8 - Abandoning PHP framework entirely.
- v0.7 - Experimenting with a working PHP/Javascript combo.
- v0.6 - Custom cryptographic PRNG algorithm for javascript.
- v0.5 - Transitioning from PHP  to javascript.
- v0.4 - Password creation customizations.
- v0.3 - Basic features are set up.
- v0.2 - Most bugs are fixed, focus on adding features.
- v0.1 - Working version, lots of bugs to fix.
