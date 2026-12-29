# Threat model

What Passcloud v4 protects, against whom, and where it does not. The algorithms are specified in [cryptography.md](cryptography.md).

**Status: not independently audited.** The tests show that the code matches its specification and standard vectors. They do not show the design is right.

## What is worth attacking

| Asset | Where it lives |
|---|---|
| Master password | The user's head; memory during unlock |
| Recovery secret (High Security) | Wherever the user wrote it down; by default also each device's secret store (below); memory during unlock |
| Generation root, vault key, data key | Memory while unlocked. Never written |
| Derived passwords | Nowhere. Recomputed when needed |
| Kept secrets, accounts, recipes | Encrypted item files and backups |
| Profile (salts, settings) | `vault.json`, backups, profile files. Public |

## One secret behind everything

A profile has one master password (and, in High Security mode, one recovery secret). The vault key and the generation key use separate salts and separate Argon2id runs, but they are **not** two independent secrets: whoever learns the password learns both. The same holds for every future item kind derived from the root, including SSH keys and API tokens.

## Attackers

### A compromised website

A site that leaks a Passcloud password hands the attacker a test for master-password guesses: derive the same recipe and compare. It needs the profile's salt, which is public in `vault.json` and in backups; an attacker without any copy of the profile cannot test a guess, since the 128-bit salt is part of the derivation. An attacker with both guesses offline, at the cost of one Argon2id run plus two KMACs per guess.

So a leaked password does **not** leave the others categorically safe. It does not reveal them directly; with a guessable master password it reveals all of them.

A site cannot learn anything about other sites from the passwords it is given legitimately, short of that guessing.

### Offline password guessing

| The attacker has | Test per guess |
|---|---|
| Only the profile | none: there is nothing to compare with |
| One generated password and the profile | one Argon2id |
| `vault.json` or a backup | one Argon2id (the vault key) |

Argon2id makes each guess cost 64 to 256 MiB and 3 passes. It multiplies the attacker's cost; it does not add entropy. A password of 40 bits falls to a determined attacker with any memory setting.

Per-profile random salts mean work done against one person does not help against another, and nothing can be computed before the profile is known.

High Security adds 256 random bits to both Argon2id runs. Without the recovery secret, offline guessing is infeasible however weak the password is.

### Quantum-assisted generic search

Grover's algorithm roughly halves the exponent of a search, at best, and running Argon2id inside it is far beyond any described machine. AES-256, KMAC256 and SHA3-256 keep a wide margin, as does a 256-bit recovery secret. A human master password gets no protection from the choice of hash: its entropy is what counts. No public-key cryptography is used, so there is nothing for Shor's algorithm. The planned `ssh-ed25519` recipes would be the exception.

### Malicious storage or synchronization provider

Applies to a vault folder kept in iCloud Drive, Dropbox, Google Drive or Syncthing with `--vault-dir`, to a git repository it [syncs](sync.md) with, and to backups stored anywhere.

| It can | What happens |
|---|---|
| Read everything | Sees the profile, the number of accounts, sizes rounded to 512 bytes, and write times. No names, logins or secrets. It can guess the master password offline |
| Change a byte | The file fails to authenticate and is reported; it is not overwritten |
| Swap files between accounts or vaults | Fails: the vault and item IDs are authenticated |
| Change `vault.json`, for example to cheaper settings or Standard mode | The data key fails to open. Only the listed settings are accepted at all |
| Replace the whole vault with its own | It does not know the password, so it cannot make a header that opens with it |
| Delete files | The Mac, iPhone and terminal apps write them back from the device's mirror. Elsewhere data is lost. Keep backups |
| Put back an older, genuine file, or folder | A device that has seen the newer one writes it back and says so. The older version goes into the account's history |
| Put back an older `vault.json` | A device that has seen a later `revision` uses that one |
| Offer a changed `vault.json` as a conflict copy or a commit | Taken only if it opens with the master password; one for another vault is refused |
| Hold back newer changes | Nothing shows that another device's edit, deletion or rekey has not arrived |

**Older copies.** AES-GCM authenticates contents, not freshness. Freshness comes from a mirror of the encrypted files that the Mac, iPhone and terminal apps keep outside the vault folder (cryptography §7.5). It cannot help:

- a device that never saw the newer version, such as a new one;
- against someone who can write to the mirror too, which is anyone with access to the user's account on that device;
- the web app and extension, whose vault and any mirror would share one storage.

To go back on purpose, import a backup: restoring the folder is healed over.

### Git repository

What the host, and anyone with access to it, sees: the profile, the number of items and attachments, their sizes, which files each commit changes, and when. Commit messages and authors are fixed, and file names are random.

Someone with write access can also:

| It can | What happens |
|---|---|
| Force-push older history | As replay above: devices with the newer state keep it and push it again; a fresh clone gets the old one |
| Delete files | A device that has them keeps and re-adds them |
| Commit a file that does not open, or another vault | Sync stops without changing the vault |
| Commit symlinks, hooks or attributes meant to run or redirect something | Symlinks are checked out as plain files, hooks and `ext::` addresses are disabled, and nothing in a commit can configure a program |

Not covered: whoever can write to the **local** `.git` folder can make git run programs as you. A repository inside a shared or synced folder gives that to everyone who can write there.

### A share of chosen fields

Whoever holds a share file can try passphrases against it offline, as long as they keep it; whoever has the file and the passphrase has those values for good. An expiry is honored by Passcloud and by nothing else, and there is no revoking: change the credential instead. The passphrase Passcloud makes is six random words; one you type is only as good as you make it. The file says nothing about what it holds beyond its size, rounded to 512 bytes (cryptography §12).

### A shared (team) vault

Everyone with its master password is fully trusted: they can read, change and delete everything, nothing records who did, and removing their access to the repository does not take back their copy or the data key.

### Historical ciphertext

Deleting or changing something does not remove earlier copies: Git commits, cloud version history, Time Machine, old backups. All of them open with the same master password, and:

- Rekeying (`passcloud rekey`) wraps the same data key anew. Old copies of `vault.json` still give it.
- Changing the data key (a new vault from your profile, then import) protects only what is written afterwards.
- A master password guessed years later opens every old copy.

### Stolen device

Locked or switched off: the attacker has the vault folder and can guess offline, as above. Turn on full-disk encryption.

**The kept recovery secret.** So that it is typed once, High Security keeps the secret on each device by default, as 1Password does with its Secret Key: in the Keychain (Mac, iPhone), Credential Manager (Windows), the Secret Service (Linux), or, in the web app and extension, the browser's storage. It is never in the vault, a backup or a profile file. It therefore still protects against whoever gets a backup, a synced folder or a leaked password. It does **not** protect against someone who can get into the user's account on that device, and in a browser the secret is stored as it is: a copy of the browser profile has it next to the vault. Turning on *Ask for the recovery secret every time* (a vault setting, so it reaches every device) keeps it nowhere and removes what was kept.

Unlocked: everything is readable. **Settings → Auto-lock when idle** defaults to 15 minutes. On macOS, the timer uses device-wide activity, and **Lock when device locks or sleeps** can be enabled independently to cover screen lock, screen saver, sleep and user switching. **System events only** enables device locking and disables the idle timer; clients that cannot watch system events fall back to 15 minutes in that case. If multiple vaults are open, any enabled system lock or the shortest enabled timer locks them all. Use manual lock before stepping away, especially with auto-lock off.

### Compromised host

Malware with the user's rights, a keylogger, a screen recorder, a debugger, or root can take the master password as it is typed or keys from memory. Passcloud does not defend against this, in either mode.

### Malicious application update or hosted build

The strongest attack, because the application sees every secret. A strict Content Security Policy does not help against code the attacker shipped: a hosted copy of the web app can be changed between two visits, and the service worker installs updates automatically. Prefer the native apps built from source, or host the web app yourself.

There are no released binaries yet. **Release gate** before there are: signed and notarized artifacts, pinned toolchains, reproducible builds with published hashes, and an offline bundle that can be verified independently of the host.

Dependencies are pinned by `Cargo.lock` and `package-lock.json`, CI actions by commit, and CI runs `cargo audit` and `npm audit`. The only npm code in the web app is the service-worker helper `workbox-window`.

### Master password compromised

Every password of the profile is exposed (Standard mode), and every vault copy. A new master password makes new passwords: each has to be changed on its site. In High Security mode the attacker also needs the recovery secret.

### Recovery secret compromised

Back to Standard strength for that profile: the master password is then all that protects it. Make a new High Security profile and rotate.

Recovery secret **lost**: every password and the vault are lost. There is no back door and no reset.

## Memory and interfaces

- Keys, master passwords and recovery secrets in Rust are held in buffers that are zeroed when dropped, including Argon2id's memory blocks. Secret types do not print their contents, and error messages contain none.
- **Zeroing is not a guarantee.** The operating system may swap or hibernate memory, compilers may leave copies on the stack, and crash dumps may include them.
- JavaScript strings (the web app, and the field a password is typed into in the Mac and iPhone apps) and Tauri's IPC buffers cannot be wiped.
- The web app keeps keys inside its Web Worker; locking ends the worker. The WebAssembly memory is released only then.
- The Mac and iPhone apps send the window only what is on screen. A hidden password is never in it. The window may only listen for "changed" and call two commands.
- A new recovery secret can be copied, if the user asks for it, to put it somewhere safe. It is cleared like a copied password, but other programs and clipboard history can read it until then.
- The command line never takes a secret as an argument or environment variable. The clipboard helper receives it through a pipe and clears the clipboard after 30 seconds; other programs can read the clipboard in that time.
- The browser extension has `activeTab` and `scripting`. Fill writes the password on screen into the current tab's password field. It does not check that the tab is the site the password is for: check the address first.
- Randomness comes from the operating system, or `crypto.getRandomValues` in WebAssembly. If it fails, Passcloud stops.

## Fingerprint words

About 26 bits from the generation root, shown after unlock so that a mistyped password is noticed. They are not authentication: a few million tries find another password with the same words. They **are** a test for guesses, weak (many guesses pass) but real, so anyone who sees them over your shoulder learns something. They are never stored or sent, and no app offers to copy them.

## Requirements for synchronization backends

Folder and git sync meet these. Any further backend has to.

1. Items merge by the existing rules on the device; ciphertext is never merged as text.
2. Every device keeps the mirror described above; a browser needs one that the synced storage cannot reach. The documentation says what a new device, which has none, cannot detect. (The web app has no sync.)
3. Tombstones are kept until every known device has seen them, so a stale device cannot bring back a deleted account. Removing them early is an explicit choice. (They are never removed.)
4. A changed `vault.json` is accepted only after unlocking with it, and the user is told.
5. Commit messages, file names and authors reveal no site names.
6. The user is told that history keeps old ciphertext.

## Not done

- No external cryptographic review.
- No measurements on a real iPhone or Android phone, including the memory limit of an AutoFill extension. 64 MiB is the default for that reason.
- No protection against older copies for the web app and extension, or on a device that never saw the newer version (above).
- Fuzzing covers the parsers of untrusted files; it is run by hand, not in CI.
