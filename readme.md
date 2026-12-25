# What is Passcloud?

For most people, passwords are a real problem. Remembering passwords is a pain and using the same password everywhere will eventually lead to disaster. Traditional password managers solve this with random passwords kept in a database, which then becomes the thing to protect.

Passcloud _never stores your passwords_. It derives each one, on your device, from your master password and a few details about the site. Type the same details on any device and you get the same password. There is no account, no server, and no network connection involved in generating a password.

If one site leaks its password, your other sites are unaffected: each password is derived independently and reveals nothing about your master password beyond what a brute-force attack against Argon2id could recover.

## How it works (v3)

1. **Master key.** `Argon2id(master password, salt = "passcloud.v3.master", t = 3, m = 64 MiB, p = 1) → 32 bytes`. This runs once each time you enter your master password and is deliberately slow and memory-hungry, so guessing master passwords is expensive.
2. **Site key.** `HMAC-SHA256(master key, ["passcloud-v3", type, site, login, counter, year, …type options])`. The site is normalized (`https://www.GitHub.com/login` → `github.com`) and the login is trimmed and lowercased, so small typing differences don't change the password.
3. **Characters.** An HMAC-SHA256 byte stream keyed by the site key is turned into characters by unbiased rejection sampling. Character passwords always contain at least one character from every enabled set.

The salt is a fixed constant so that your master password is the only thing you need to remember. The consequence is that two people with the same master password get the same passwords, and one precomputed attack applies to all Passcloud users. **Use a long, unique master password**, such as five or more diceware words rolled with real dice. Don't use Passcloud's own Diceware type for this: its words come from your master password, so they can't protect it.

Below the master password field, Passcloud shows two **fingerprint words** derived from your master key alone, picked from the same EFF wordlist as the Diceware type. The same master password always shows the same two words. Learn yours: if they look different, you mistyped the master password. Hover over them for an explanation; click them to copy. About 26 bits is plenty to catch a typo (roughly a 1 in 60 million chance that a typo shows the same words), but the words are derived from your key, so treat them like a site password and don't post them publicly.

## For Any Purpose

| Type | Output |
|---|---|
| Password | 8–64 characters from the sets you enable: letters, digits, symbols, extended characters. Options: no repeated characters; keep look-alikes apart, so no two of `_ i I l L 1 \| o O 0` ever sit side by side |
| PIN | 4, 6, or 8 digits |
| Username | 12–16 lowercase letters and digits, starting with a letter |
| Phrase | 4–8 pronounceable pseudo-words, as a sentence |
| Pronounceable | Two capitalized pseudo-words joined by one space, 16 characters total, e.g. `Stoustee Roozose` (about 48 bits) |
| Diceware words | 4–8 words from the [EFF large wordlist](https://www.eff.org/dice), repeatable (see below) |

Pronounceable words alternate consonant and vowel sounds (`tr`, `ch`, `ea`, `ou`, …) so they're easy to say and type. That costs strength: at about 48 bits, the Pronounceable type is far stronger than an 8-letter word, but weaker than a 16-character Password (about 100 bits) or 6 diceware words (about 77 bits).

The **counter** gives you a new password for the same site (for example after a breach). **Change every year** mixes the year into the password, so it changes each January; set the year field back to get last year's password.

### Diceware words are repeatable

Classic diceware picks each word by rolling five physical dice, so every roll is new and can never be reproduced. **Passcloud's Diceware type does not roll dice.** It uses the same 7,776-word EFF list, but picks the words from your master key and the site's settings (site, login, counter, year, length), exactly like every other type. Enter the same details on any device and you get the same words; change any of them and you get different ones. Each word still carries about 12.9 bits, so 6 words are about 77 bits.

## Saved Sites and Backups

Passcloud can remember each site's settings (login, type, length, counter, options) so you don't have to. It never saves passwords or your master password. Saved settings are encrypted with AES-256-GCM under a key derived from your master key, and stored only in this browser.

To move them to another device, use **Export backup** and **Import backup**. The backup file is encrypted the same way, so you can keep it in iCloud Drive, Dropbox, or on a USB stick. Importing requires the same master password.

If the saved settings on a device were made with a different master password, Passcloud won't overwrite them until you explicitly discard them. That way a mistyped master password can't wipe your saved sites.

## Limits

- Changing your master password changes every password. There is no way to rotate it gradually.
- The web app and the browser extension can't store a password that a site gave you; they only generate. The [Mac app](#mac-app), the [iPhone app](#iphone-app) and the [command line](#command-line) can keep one, encrypted.
- Copy clears the clipboard after 30 seconds, but only while Passcloud stays open. Browsers refuse clipboard writes from closed or unfocused pages.

## Mac App

The Mac app and the full-screen terminal app are the same Passcloud in two places. They look alike, make the same passwords and share one vault, so use whichever you like. You can even have both open: what you save in one shows up in the other.

There is no ready-made download yet, so you build it with [Rust](https://rustup.rs) and Node:

```sh
npm install
npm run app
```

Then drag `target/release/bundle/macos/Passcloud.app` to your Applications folder. It needs macOS 14.5 or later, and is built for the kind of Mac you build it on.

Type to find an account, or type any site to make its password, then press Enter to copy it. `⌘K` lists everything else, the menu bar has the shortcuts, and everything can be clicked. It locks itself after five minutes without use.

Everything under [Command Line](#command-line) about bringing your saved sites over, keeping secrets, where things are and the clipboard is true of the Mac app too.

## iPhone App

The same app again, laid out for a finger. It finds, makes, copies, shows and changes passwords, and keeps secrets. It can't fill passwords into Safari or other apps yet, so you copy and paste.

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

- **Your accounts.** The phone has its own vault, and nothing syncs yet. Export a backup on your Mac, get the file to your phone with AirDrop or iCloud Drive, then choose *commands → Import a backup*. *Export a backup* goes the other way. Importing merges, so you can do it again whenever something changes.
- **Clipboard.** iOS clears a copied password after 30 seconds, and doesn't share it with your other devices.
- **Leaving the app.** Passcloud hides its screen in the app switcher and hides a password you had on show. It locks after five minutes without use, counting time spent in other apps.

## Command Line

`passcloud` makes the same passwords in a terminal, on macOS, Windows and Linux. It is new and has no ready-made downloads yet, so you build it with [Rust](https://rustup.rs):

```sh
cargo install --locked --path crates/passcloud-cli
```

Run `passcloud` alone for the full-screen app. Type to find an account, or type any site to make its password, then press Enter to copy it. `ctrl+p` lists everything else. It locks itself after five minutes without use.

Or use one command at a time:

```sh
passcloud get github.com spencer           # copy a password
passcloud get github.com --print           # write it out instead
passcloud save github.com spencer          # remember how it is made
passcloud save github.com --counter 2      # move to a new password
passcloud list
passcloud export backup.passcloud
passcloud fingerprint
```

`passcloud get --help` lists the recipe options. Every command asks for your master password. A script can send it as the first line of standard input with `--master-stdin`; there is no option to pass it as an argument, because other programs can read those.

**Bring your saved sites over.** Use **Export backup** in the web app, then `passcloud import <file>`, or File → Import Backup in the Mac app. Every password stays the same. If you changed an account's settings since, importing keeps yours and tells you.

**Keep a secret.** For a password someone else chose, such as a Wi-Fi password, use *Keep a secret* in the full-screen app or the Mac app. Unlike the others it can't be made again from your master password, so export a backup.

**Where things are.** The vault is a folder with one encrypted file per account, named at random: `~/Library/Application Support/passcloud/default` on macOS, `~/.local/share/passcloud/default` on Linux, and `%APPDATA%\passcloud\data\default` on Windows. `--vault-dir` picks another folder. Nothing is written until you first save something.

**Clipboard.** A copied password is cleared after 30 seconds, even if you have closed Passcloud, unless you copied something else since. Clipboard history is asked to skip it. Without a clipboard, for example over SSH, use `--print`.

## Browser Extension

The extension opens Passcloud in a popup, fills in the current tab's site, and can fill the password into the page's password field. It requests only `activeTab` and `scripting`: it can read a tab and fill a field only when you click the toolbar button, and it never runs on pages in the background.

```sh
npm run build:ext
```

Then load `dist-ext/` as an unpacked extension (Chrome or Edge: `chrome://extensions` → Developer mode → Load unpacked). The extension keeps its own saved sites; move them with export and import.

## Run Your Own Passcloud

You shouldn't implicitly trust any hosted copy of Passcloud, including the official one. It's a static site, so hosting your own on Cloudflare is free and takes a few minutes:

```sh
npm install
npx wrangler login
npm run deploy
```

This builds the app and deploys it as Cloudflare Workers static assets. No Worker code runs; `public/_headers` sets a strict Content Security Policy. Once loaded, Passcloud works offline and can be installed as an app from the browser menu.

### Development

```sh
npm run dev       # local dev server
npm test          # unit tests, including fixed v3 test vectors
npm run check     # TypeScript

npm run app:dev   # the Mac app
npm run ios:sim   # the iPhone app, in the open simulator

cargo test        # the Rust core, what the apps do, and the commands
cargo clippy --all-targets -- -D warnings
```

The test vectors in `test/core.test.ts` define the v3 algorithm. If a change makes them fail, it changes users' passwords.

The algorithm exists twice: in TypeScript (`src/core`) for the web app and extension, and in Rust (`crates/passcloud-core`) for the command line. `npm run golden` records what the TypeScript one does in `crates/passcloud-core/tests/golden.jsonl`, and the Rust tests check every line of it. Where the design is going is in [docs/v4-spec.md](docs/v4-spec.md).

# Licensing Information

Passcloud is free software (GPLv3). You can read the code on [GitHub](https://github.com/spencerthayer/Passcloud) and send feedback, file issues, or contribute there.

The diceware and fingerprint words come from the EFF large wordlist by the Electronic Frontier Foundation, licensed [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/).

The interface is set in [Switzer](https://www.fontshare.com/fonts/switzer) by Indian Type Foundry (ITF Free Font License). Passwords and numbers use [Atkinson Hyperlegible Mono](https://www.brailleinstitute.org/freefont/) by the Braille Institute (SIL Open Font License), chosen because it keeps look-alike characters such as `l`, `1`, `I`, `O` and `0` distinct. Both are bundled so the app works offline.

## Terms of Service

These terms are made available under a [Creative Commons Attribution-ShareAlike license](http://creativecommons.org/licenses/by-sa/3.0/).

The user acknowledges and agrees that Passcloud neither makes any representations or warranties with respect to Passcloud products and services nor assumes any liability with respect to its use.

## Privacy Policy

Passcloud collects nothing. It has no server-side component, no analytics, and no accounts. Everything you type stays in your browser. Saved site settings live encrypted in your browser's local storage and in any backup files you export yourself.

# Version Information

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
