# Recovery and migration

## What you need to get your passwords back

| Mode | Needed |
|---|---|
| Standard | master password **and** profile (a profile file, a backup, or the vault folder) |
| High Security | the same, **and** the recovery secret |

The master password alone is not enough: each profile has a random salt. Without the profile, nobody can make your passwords again, including you.

Keep a copy of the profile somewhere other than the device. It is not secret:

```sh
passcloud profile > passcloud-profile.json
```

The apps ask you to do this right after a vault is made, and again at each unlock until a profile or backup has been saved. Later: *commands → Export recovery profile*. The file also carries your settings.

A backup (`passcloud export`, *Export a backup*) holds the profile and your accounts. It is encrypted, but someone who has it can try passwords against it.

**Recovery secret.** It is shown once, when the vault is made. Write it on paper, or store it in a place that does not also hold your backups. Each device then keeps a copy in its own secret store, so you type it once per device, unless *Ask for the recovery secret every time* is on. It is in no export, so **the device copy is not your backup**: a lost or wiped device takes it along. It has a check code, so a mistyped character is reported.

## Setting up another device

| You have | Command line | Apps |
|---|---|---|
| A backup | `passcloud init --from backup.passcloud` | *I already use Passcloud* on the first screen |
| A profile file | `passcloud init --from passcloud-profile.json` | the same; the password is typed twice |

A backup checks your password. A profile file cannot: a typo gives a working vault with other passwords, so compare the fingerprint words with the ones you know.

`passcloud init` alone, or *I'm new to Passcloud*, makes a **new** profile, whose passwords differ from every other profile's, even with the same master password.

Devices set up from the same profile can import each other's backups. A backup of another profile is refused, because its recipes would give other passwords.

## Vault key settings

`passcloud rekey [--memory 64|128|256]` locks the vault again with a new salt, and optionally more memory. No password changes. It does not protect older copies of the vault ([threat model](threat-model.md#historical-ciphertext)).

The memory size of the **profile** cannot be changed: it is part of every password. To use another, make a new profile and change your passwords on each site.

## Lost or exposed

| What happened | Do |
|---|---|
| Master password forgotten | Nothing can recover it |
| Master password exposed | Make a new vault with a new password; change every password on its site |
| Recovery secret lost, vault still open somewhere | Show and change each password now; it cannot be opened again once locked |
| Recovery secret exposed | New High Security vault; change the passwords |
| Profile lost, vault folder present | `passcloud profile` |
| Vault folder or `vault.json` lost, on a device that used it | The app says the vault is missing and brings it back from the device's copy with your master password |
| `vault.json` lost, item files present, elsewhere | Restore it from a backup of the folder, or `init --from` a `.passcloud` backup of this vault into the same folder: newer accounts there are kept. A file the backup's key cannot open stops it |
| A sync tool or restore put back older files | Nothing: the newer changes are written back, and you are told |

## Coming from earlier versions

Passcloud 4 is a new start. It reads nothing made by version 3 or by the pre-release builds of version 4, and makes different passwords from the same master password.

| You have | What happens |
|---|---|
| Version 3 saved sites in a browser (`passcloud.vault` in local storage) | Left where it is, untouched and unused. Version 4 stores under `passcloud.v4.vault` |
| A version 3 backup file | Refused with a message. The file is not changed |
| A vault folder from a version 4 pre-release | Refused: "from a pre-release". Nothing in it is changed. Move the folder away |

To move accounts over, open the old release (from the Git history), and for each site: generate the old password, make the new one in version 4, change it on the site, then save the recipe. Passwords that were kept rather than derived have to be copied by hand.

## Future changes

Version 4 vaults are meant to stay readable.

- An algorithm change is a new suite or recipe kind with its own identifier and vectors. Existing recipes keep their derivation.
- Moving an account to a new derivation is something you do, per account: preview the new password, change it on the site, confirm, save. The old recipe stays in the account's history. Nothing is migrated automatically.
- A new vault format is written only by an explicit step that keeps the source until the result has been checked.
- Unknown suites, kinds and versions are refused, never guessed at.
