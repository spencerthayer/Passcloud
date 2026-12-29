# Sync

A vault is a folder of encrypted files. Two ways keep it on several devices. Pick one per vault.

| | Folder a sync service keeps | Git |
|---|---|---|
| Works with | iCloud Drive, Dropbox, Google Drive, Syncthing | GitHub and other hosts, a server over SSH, a bare repository on a disk |
| Who moves the files | The service | `passcloud sync`, with the `git` installed on the computer |
| Mac, Windows, Linux | Yes | Yes |
| iPhone, iPad | No: the app keeps its vault in its own storage | No |
| Web app, browser extension | No: the vault is in the browser | No |

Where there is no sync, export an encrypted backup and import it on the other device.

**Do not put a git vault inside a synced folder.** Sync services copy `.git` file by file and break it. Also, whoever can write to that folder can change git's settings, which can run programs on your computer.

## A synced folder

Put the vault folder in the service's folder and point Passcloud at it:

```bash
passcloud --vault-dir ~/Dropbox/passcloud init
passcloud --vault-dir ~/Dropbox/passcloud sync
```

On another computer, wait for the service to deliver the folder, then use the same `--vault-dir`. The Mac app takes `--vault-dir` too.

`sync` handles what the service leaves behind:

- **Conflict copies** (`x 2.pc`, `x (conflicted copy).pc`, `x (1).pc`, `x.sync-conflict-….pc`, and the same for `vault.json` and attachment files) are merged into the vault and removed. A copy that does not open is left where it is.
- **Files still downloading** are left alone and listed. Run `sync` again when the service has finished. A file that does not open is never written over.
- **A renamed or cut `vault.json`** is put back from a copy that opens with your master password.

Keep the folder available offline in the service's settings, so that files are really on the computer.

## Git

On the first computer, open **Commands → Sync**:

### Create a private GitHub repository in the app

1. Install [GitHub CLI](https://cli.github.com/) (`brew install gh` on macOS with Homebrew). If Passcloud cannot find it, reopen Passcloud after installing.
2. Choose **Sign in to GitHub…**. Copy the one-time code and open [GitHub's device sign-in page](https://github.com/login/device) from the app. Enter the code on GitHub and approve GitHub CLI access for the account you intend to use. Passcloud shows when sign-in finishes. Press Esc to cancel a pending sign-in. Skip this step if GitHub CLI is already signed in to the right account.
3. Return to **Sync** and choose **Create a private GitHub repository…**. Enter `owner/repository` and confirm the name. Passcloud creates an empty private repository on `github.com` and syncs the current vault. It sets up GitHub CLI as the HTTPS credential helper for this repository in the vault's local git configuration. No terminal sign-in or global git configuration is required.

If the repository was created and connected but the first sync failed, check the network and sign-in, then choose **Sync now**. If local setup failed before connecting, use **Connect a git repository** with the private URL shown after fixing the local error.

### Use an existing repository

**Connect a git repository** uses an existing empty private repository or one that already holds this vault. This works with GitHub, other Git hosts, and bare repositories on disk.

To connect an existing repository from the command line:

```bash
passcloud sync init git@github.com:you/vault.git
```

On every other computer:

```bash
passcloud sync clone git@github.com:you/vault.git
passcloud list
```

The clone opens with the vault's master password (and recovery secret, for High Security). Clone before making a vault there: `passcloud init` makes a different vault, and a repository holding another vault is refused.

Day to day:

| Command | Does |
|---|---|
| `passcloud sync` | Commits this device's changes, takes in the repository's, pushes |
| `passcloud sync pull` | Takes changes in without sending |
| `passcloud sync push` | Sends, if the repository has nothing new |
| `passcloud sync status` | What is not committed, to send, or to take in. No network, no password |

Nothing syncs by itself: run `passcloud sync`, or in an app open the commands and choose **Sync**. Apps never ask git for a password. For a manually connected or cloned repository, set up an SSH agent or a credential helper on that device first.

**Credentials belong to git and its helpers.** GitHub CLI handles browser authorization and stores its own credential. It prefers the system credential store and may fall back to its own config file if secure storage is unavailable. Passcloud does not read or store the token, and refuses an HTTPS address that contains one.

**What the repository holds:** `vault.json`, `items/*.pc`, `attachments/*.pc` and a `.gitignore` that keeps everything else out. Commits are named "Passcloud sync", by "Passcloud". Git never merges a vault file: Passcloud merges them, then commits the result. If a file in the repository does not open, nothing is changed and you are told.

**History keeps everything.** Deleting a record, rekeying, or removing a file does not remove it from earlier commits, clones or the host's backups. All of it opens with the same master password. Removing a vault from a device leaves the `.git` folder behind: delete the folder to remove the history from that device.

## How changes are merged

Each record is one file and merges on its own.

- Two edits of one record: the **newer one wins**, and the older one goes into the record's history. History keeps the title and fields, the last 20 versions. Tags, folder and favorite of the older edit are not kept. `sync` names the records this happened to.
- Deleted for good on one device, edited on another: whichever happened later wins. A record moved to the trash behaves like any edit.
- Edits of different records never clash.
- Settings merge choice by choice.
- Attached files never change once written, so they are copied as they are. One removed on a device stays removed unless a record still refers to it.
- After `passcloud rekey` on one device, the others take the new `vault.json` only if it opens with your master password. Apps then ask you to unlock again.

"Newer" is decided by the devices' clocks.

## Sharing with a team

A shared vault is a **separate vault** with its own master password, in its own repository or folder. Never share your personal vault or its password.

```bash
passcloud --vault-dir ~/vaults/team init
passcloud --vault-dir ~/vaults/team sync init git@github.com:org/team-vault.git
```

Teammates run `sync clone` into a folder of their own and get the master password from you over a safe channel.

- Everyone with the password can read and change everything. There are no roles, and commits do not say who made a change.
- Passwords made from this vault's profile differ from those of your personal vault, even for the same site and login.
- Removing someone from the repository does not take away what they already have. Make a new vault and change the passwords.

## What this does not protect against

Someone who can write to the repository or the synced folder cannot read or forge records, but can:

- **Replay.** Put back an older state. A device that has seen the newer one keeps it; a new device, such as a fresh clone, cannot tell, and gets old passwords, deleted records and old key settings.
- **Withhold.** Stop newer changes from arriving. Nothing shows that another device's edit, deletion or rekey is missing.
- **Delete.** Devices that have the files keep them and send them again; a new device never gets them.
- **Block sync** with a file that does not open.
- **See** how many items there are, their sizes, which ones change and when, and guess the master password offline.

Keep backups made with `passcloud export`. See the [threat model](threat-model.md).
